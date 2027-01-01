use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, Weak},
    time::Duration,
};

use async_trait::async_trait;
use chelauncher_core::{DownloadActivity, DownloadManager, DownloadRequest};
use chelauncher_domain::{DomainError, Result};
use futures_util::StreamExt;
use reqwest::{
    Response, StatusCode, Url,
    header::{self, HeaderMap, HeaderName, HeaderValue},
    redirect::{Action, Attempt, Policy},
};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::{
    hash::{file_matches, verify_file},
    proxy::SharedClient,
    transfers::{Ticket, TransferCenter},
};

/// Attempts that end without new bytes on disk; attempts that got further are not counted.
const MAX_ATTEMPTS: u32 = 6;
/// Bounds attempts that keep making progress, so a misbehaving server cannot loop forever.
const MAX_TOTAL_ATTEMPTS: u32 = 30;
const FIRST_RETRY_DELAY: Duration = Duration::from_millis(500);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(8);
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);
// A hung TLS handshake moves on to the next attempt instead of eating the budget.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
// Idle time until the headers and between body chunks. There is no total deadline:
// a slow but alive transfer must finish, a frozen VPN link must fail fast.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const RENAME_ATTEMPTS: u32 = 6;
const OPEN_ATTEMPTS: u32 = 3;

#[derive(Debug, Clone)]
pub struct HttpDownloadManager {
    center: Arc<TransferCenter>,
    client: SharedClient,
    /// For requests with custom credentials: redirects never leave the original host.
    authenticated_client: SharedClient,
    first_retry_delay: Duration,
    activity: Arc<DownloadActivity>,
    /// One lock per destination, so concurrent requests for a file never share a `.part`.
    destinations: Arc<Mutex<HashMap<PathBuf, Weak<tokio::sync::Mutex<()>>>>>,
}

/// Why an attempt failed, which decides what happens to the partial file.
enum Failure {
    /// Worth another attempt; the partial file is kept for resuming.
    Transient {
        error: DomainError,
        retry_after: Option<Duration>,
    },
    /// The partial file is wrong; the next attempt starts from zero.
    Corrupt(DomainError),
    /// Another attempt cannot help.
    Fatal(DomainError),
}

/// What the attempts of one download learned about continuing its partial file.
#[derive(Default)]
struct Resume {
    /// `ETag` or `Last-Modified` of the file being continued.
    validator: Option<HeaderValue>,
    /// A whole body came back for `If-Range`: the header is not sent again in this call, and
    /// the validator of a continued body is compared here instead.
    if_range_ignored: bool,
}

impl HttpDownloadManager {
    pub fn new() -> Result<Self> {
        Self::with_timing(READ_TIMEOUT, FIRST_RETRY_DELAY)
    }

    fn with_timing(read_timeout: Duration, first_retry_delay: Duration) -> Result<Self> {
        Ok(Self {
            center: Arc::default(),
            client: download_client(read_timeout, || Policy::limited(10))?,
            authenticated_client: download_client(read_timeout, || {
                Policy::custom(same_host_redirect)
            })?,
            first_retry_delay,
            activity: Arc::default(),
            destinations: Arc::default(),
        })
    }

    /// Reuse transport and destination locks without counting other jobs in the launch bar.
    #[must_use]
    pub fn separate_progress(&self) -> Self {
        Self {
            activity: Arc::default(),
            ..self.clone()
        }
    }

    /// Counters of every download made through this manager, for progress display.
    pub fn activity(&self) -> Arc<DownloadActivity> {
        self.activity.clone()
    }

    /// Live transfers shared even when a caller has its own progress counters.
    pub fn center(&self) -> &TransferCenter {
        &self.center
    }

    /// Also used by pack downloads with a more restrictive redirect policy.
    #[must_use]
    pub fn shared_center(&self) -> Arc<TransferCenter> {
        self.center.clone()
    }

    fn destination_lock(&self, destination: &Path) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self
            .destinations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        locks.retain(|_, lock| lock.strong_count() > 0);
        if let Some(lock) = locks.get(destination).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        locks.insert(destination.to_path_buf(), Arc::downgrade(&lock));
        lock
    }

    fn retry_delay(&self, failures: u32) -> Duration {
        self.first_retry_delay
            .saturating_mul(2_u32.pow(failures.saturating_sub(1).min(16)))
            .min(MAX_RETRY_DELAY)
    }

    async fn download_once(
        &self,
        request: &DownloadRequest,
        part_path: &Path,
        resume: &mut Resume,
        ticket: &Ticket,
        cancellation: &CancellationToken,
    ) -> std::result::Result<(), Failure> {
        let mut headers = request_headers(request).map_err(Failure::Fatal)?;
        let offset = resume_offset(request, part_path, resume.validator.is_some()).await;
        // A known hash already notices a file that changed meanwhile, and Mojang's hosts answer
        // every `If-Range`, even with their own `ETag`, with the whole file.
        let if_range = resume
            .validator
            .clone()
            .filter(|_| offset > 0 && request.expected_hash.is_none() && !resume.if_range_ignored);
        if offset > 0 {
            let range = HeaderValue::from_str(&format!("bytes={offset}-"))
                .map_err(|error| Failure::Fatal(DomainError::Internal(error.to_string())))?;
            headers.insert(header::RANGE, range);
            if let Some(validator) = &if_range {
                headers.insert(header::IF_RANGE, validator.clone());
            }
        }
        let client = if request.sensitive_header_names.is_empty() {
            self.client.current()
        } else {
            self.authenticated_client.current()
        };
        let response = tokio::select! {
            () = cancellation.cancelled() => return Err(Failure::Fatal(cancelled())),
            response = client.get(request.url.clone()).headers(headers).send() => {
                response.map_err(|error| transport_failure(&error))?
            }
        };
        let (response, start) = accept_response(request, response, offset)?;
        if let (Some(expected), Some(remaining)) =
            (request.expected_size, response.content_length())
            && expected != start + remaining
        {
            return Err(Failure::Fatal(integrity_failure(
                request,
                format!(
                    "expected {expected} bytes but server announced {}",
                    start + remaining
                ),
            )));
        }
        // A whole new body replaces the validator; a continued one keeps it if none is repeated.
        let current = resume_validator(response.headers());
        if start == 0 {
            // Either the file changed or the server ignores `If-Range`: then a bare `Range`
            // keeps the progress of the next attempts instead of fetching the file whole again.
            resume.if_range_ignored |= if_range.is_some();
            resume.validator = current;
        } else if let Some(current) = current {
            if if_range.is_none()
                && request.expected_hash.is_none()
                && resume.validator.as_ref() != Some(&current)
            {
                return Err(Failure::Corrupt(integrity_failure(
                    request,
                    "file changed on the server during the download",
                )));
            }
            resume.validator = Some(current);
        }

        ticket.start(start, response.content_length());
        let downloaded = self
            .receive(request, response, part_path, start, ticket, cancellation)
            .await?;
        if let Some(expected) = request.expected_size
            && downloaded != expected
        {
            // The stream ended early: the next attempt continues from here.
            return Err(Failure::Transient {
                error: integrity_failure(
                    request,
                    format!("expected {expected} bytes but received {downloaded}"),
                ),
                retry_after: None,
            });
        }
        // The file is complete here: a scanner holding it is waited out, a retry would fetch it again.
        if let Some(expected) = &request.expected_hash
            && !unlocked(part_path, RENAME_ATTEMPTS, cancellation, || {
                file_matches(part_path, expected)
            })
            .await?
        {
            return Err(Failure::Corrupt(integrity_failure(
                request,
                "cryptographic hash mismatch",
            )));
        }
        Ok(())
    }

    /// Writes the body after the first `start` bytes of the partial file and returns its new length.
    async fn receive(
        &self,
        request: &DownloadRequest,
        response: Response,
        part_path: &Path,
        start: u64,
        ticket: &Ticket,
        cancellation: &CancellationToken,
    ) -> std::result::Result<u64, Failure> {
        // A short wait covers a just-deleted `.part` that is still pending deletion.
        let mut file = unlocked(part_path, OPEN_ATTEMPTS, cancellation, || async {
            if start > 0 {
                tokio::fs::OpenOptions::new()
                    .append(true)
                    .open(part_path)
                    .await
            } else {
                tokio::fs::File::create(part_path).await
            }
        })
        .await?;
        let mut downloaded = start;
        let mut stream = response.bytes_stream();
        let received = async {
            loop {
                if !ticket.allow(0, cancellation).await {
                    return Err(Failure::Fatal(cancelled()));
                }
                let chunk = tokio::select! {
                    () = cancellation.cancelled() => return Err(Failure::Fatal(cancelled())),
                    chunk = stream.next() => chunk,
                };
                let Some(chunk) = chunk else {
                    return Ok(());
                };
                let chunk = chunk.map_err(|error| transport_failure(&error))?;
                downloaded = downloaded.saturating_add(chunk.len() as u64);
                if let Some(expected) = request.expected_size
                    && downloaded > expected
                {
                    return Err(Failure::Corrupt(integrity_failure(
                        request,
                        "download exceeded declared size",
                    )));
                }
                for block in chunk.chunks(ticket.quantum()) {
                    let bytes = block.len() as u64;
                    if !ticket.allow(bytes, cancellation).await {
                        return Err(Failure::Fatal(cancelled()));
                    }
                    file.write_all(block)
                        .await
                        .map_err(|error| part_failure(part_path, &error))?;
                    self.activity.received(bytes);
                    ticket.received(bytes);
                }
            }
        }
        .await;
        // Also after a failure: waits for the last write, so a resume starts at the real end.
        let flushed = file
            .flush()
            .await
            .map_err(|error| part_failure(part_path, &error));
        received?;
        flushed?;
        Ok(downloaded)
    }
}

#[async_trait]
impl DownloadManager for HttpDownloadManager {
    async fn download(
        &self,
        request: &DownloadRequest,
        cancellation: CancellationToken,
    ) -> Result<std::path::PathBuf> {
        if !trusted_scheme(&request.url) {
            return Err(DomainError::InvalidInput {
                field: "download.url",
                reason: "only HTTPS downloads are accepted".into(),
            });
        }
        if request.destination.file_name().is_none() {
            return Err(DomainError::InvalidInput {
                field: "download.destination",
                reason: "destination must name a file".into(),
            });
        }
        // Installers share libraries; a second request for a file waits and then finds it ready.
        let lock = self.destination_lock(&request.destination);
        let _guard = tokio::select! {
            () = cancellation.cancelled() => return Err(cancelled()),
            guard = lock.lock() => guard,
        };
        if is_downloaded(request).await? {
            self.activity.file_done();
            return Ok(request.destination.clone());
        }

        let parent = request
            .destination
            .parent()
            .ok_or_else(|| DomainError::InvalidInput {
                field: "download.destination",
                reason: "destination has no parent directory".into(),
            })?;
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;
        let part_path = part_path(&request.destination);

        let mut ticket = self
            .center
            .enqueue(&request.destination, request.expected_size);
        let mut resume = Resume::default();
        let mut failures = 0;
        let mut furthest = 0;
        let mut attempt = 0;
        loop {
            if !ticket.allow(0, &cancellation).await {
                return Err(cancelled());
            }
            attempt += 1;
            info!(url = %request.url, attempt, "starting download");
            let failure = match self
                .download_once(request, &part_path, &mut resume, &ticket, &cancellation)
                .await
            {
                Ok(()) => {
                    replace_file(&part_path, &request.destination, &cancellation).await?;
                    ticket.complete();
                    self.activity.file_done();
                    return Ok(request.destination.clone());
                }
                Err(failure) => failure,
            };
            let (error, retry_after) = match failure {
                Failure::Fatal(error) => {
                    // A cancelled download is resumed next time.
                    if !cancellation.is_cancelled() {
                        let _ = tokio::fs::remove_file(&part_path).await;
                    }
                    return Err(error);
                }
                Failure::Corrupt(error) => {
                    let _ = tokio::fs::remove_file(&part_path).await;
                    resume.validator = None;
                    failures += 1;
                    (error, None)
                }
                Failure::Transient { error, retry_after } => {
                    // A flaky but working link must finish: attempts that got further are free.
                    let length = file_length(&part_path).await;
                    if length > furthest {
                        furthest = length;
                    } else {
                        failures += 1;
                    }
                    (error, retry_after)
                }
            };
            warn!(url = %request.url, attempt, error = %error, "download attempt failed");
            if failures >= MAX_ATTEMPTS || attempt >= MAX_TOTAL_ATTEMPTS {
                return Err(match error {
                    // Wrong bytes from a reachable server or a locked file are not an outage.
                    error @ (DomainError::IntegrityFailure { .. } | DomainError::Io(_)) => error,
                    error => DomainError::ExternalServiceUnavailable(format!(
                        "download failed after {attempt} attempts: {error}"
                    )),
                });
            }
            let delay = self
                .retry_delay(failures)
                .max(retry_after.unwrap_or_default().min(MAX_RETRY_AFTER));
            tokio::select! {
                () = cancellation.cancelled() => return Err(cancelled()),
                () = tokio::time::sleep(delay) => {}
            }
        }
    }

    fn plan(&self, files: usize) {
        self.activity.plan(files);
    }
}

/// Checks the answer status and returns where its body starts in the file.
fn accept_response(
    request: &DownloadRequest,
    response: Response,
    offset: u64,
) -> std::result::Result<(Response, u64), Failure> {
    let status = response.status();
    if matches!(status.as_u16(), 401 | 403) && request.headers.contains_key("x-api-key") {
        return Err(Failure::Fatal(DomainError::AuthenticationRequired(
            "CurseForge",
        )));
    }
    if status.is_redirection() {
        return Err(Failure::Fatal(integrity_failure(
            request,
            "download redirected outside the trusted host",
        )));
    }
    if status == StatusCode::RANGE_NOT_SATISFIABLE && offset > 0 {
        return Err(Failure::Corrupt(integrity_failure(
            request,
            "partial download does not match the server copy",
        )));
    }
    let retry_after = retry_after(&response);
    let response = response.error_for_status().map_err(|error| {
        let error = DomainError::ExternalServiceUnavailable(error.to_string());
        if status.is_server_error()
            || matches!(
                status,
                StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS
            )
        {
            Failure::Transient { error, retry_after }
        } else {
            Failure::Fatal(error)
        }
    })?;

    // The server decides whether it continues the partial file or sends it whole.
    let start = if status == StatusCode::PARTIAL_CONTENT {
        if content_range_start(&response) != Some(offset) {
            return Err(Failure::Corrupt(integrity_failure(
                request,
                "server resumed the download at an unexpected position",
            )));
        }
        offset
    } else {
        0
    };
    Ok((response, start))
}

/// Every download client is built here, so all of them share timeouts and identification.
fn download_client(read_timeout: Duration, redirect: fn() -> Policy) -> Result<SharedClient> {
    SharedClient::new(move |builder| {
        let builder = builder
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(read_timeout)
            .redirect(redirect())
            .user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")));
        // Test servers listen on loopback, which a system proxy must not intercept.
        #[cfg(test)]
        let builder = builder.no_proxy();
        builder
    })
}

// Custom credentials must never follow redirects to an unrelated host. The client is shared
// by all authenticated downloads, so the original host comes from the redirect chain.
fn same_host_redirect(attempt: Attempt<'_>) -> Action {
    let original_host = attempt
        .previous()
        .first()
        .and_then(Url::host_str)
        .unwrap_or_default();
    let host = attempt.url().host_str().unwrap_or_default();
    let allowed = attempt.previous().len() < 10
        && trusted_scheme(attempt.url())
        && (host == original_host
            || (original_host.ends_with(".forgecdn.net") && host.ends_with(".forgecdn.net")));
    if allowed {
        attempt.follow()
    } else {
        attempt.stop()
    }
}

/// Only HTTPS is trusted; the unit tests serve plain HTTP from loopback.
fn trusted_scheme(url: &Url) -> bool {
    url.scheme() == "https"
        || (cfg!(test) && matches!(url.host_str(), Some("127.0.0.1" | "localhost")))
}

/// Whether the destination already holds the requested file.
async fn is_downloaded(request: &DownloadRequest) -> Result<bool> {
    if !tokio::fs::try_exists(&request.destination)
        .await
        .map_err(|error| DomainError::Io(error.to_string()))?
    {
        return Ok(false);
    }
    Ok(match &request.expected_hash {
        Some(expected) => verify_file(&request.destination, expected).await?,
        None => request.expected_size.is_none_or(|size| {
            std::fs::metadata(&request.destination).is_ok_and(|metadata| metadata.len() == size)
        }),
    })
}

fn part_path(destination: &Path) -> std::path::PathBuf {
    let mut filename = destination
        .file_name()
        .map_or_else(|| OsString::from("download"), OsString::from);
    filename.push(".part");
    destination.with_file_name(filename)
}

/// Where the next attempt continues the partial file, or 0 to start over.
async fn resume_offset(request: &DownloadRequest, part_path: &Path, has_validator: bool) -> u64 {
    // Without a hash or a validator nothing would notice that the file changed in between.
    if request.expected_hash.is_none() && !has_validator {
        return 0;
    }
    let length = file_length(part_path).await;
    if request.expected_size.is_some_and(|size| length >= size) {
        0
    } else {
        length
    }
}

async fn file_length(path: &Path) -> u64 {
    tokio::fs::metadata(path)
        .await
        .map_or(0, |metadata| metadata.len())
}

/// `If-Range` needs a strong validator: an exact entity tag, otherwise the modification date.
///
/// Azure storage behind Mojang's hosts sends unquoted tags that it never matches itself.
fn resume_validator(headers: &HeaderMap) -> Option<HeaderValue> {
    headers
        .get(header::ETAG)
        .filter(|tag| {
            let tag = tag.as_bytes();
            tag.len() >= 2 && tag.starts_with(b"\"") && tag.ends_with(b"\"")
        })
        .or_else(|| headers.get(header::LAST_MODIFIED))
        .cloned()
}

/// The first byte position of a `Content-Range: bytes start-end/total` answer.
fn content_range_start(response: &Response) -> Option<u64> {
    let value = response
        .headers()
        .get(header::CONTENT_RANGE)?
        .to_str()
        .ok()?;
    let (start, _) = value.strip_prefix("bytes ")?.split_once('-')?;
    start.trim().parse().ok()
}

/// Only the delay in seconds is understood; a date falls back to the usual backoff.
fn retry_after(response: &Response) -> Option<Duration> {
    let seconds = response
        .headers()
        .get(header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()?;
    Some(Duration::from_secs(seconds))
}

/// Connection, timeout and body errors are retried; a request that cannot be built is not.
fn transport_failure(error: &reqwest::Error) -> Failure {
    let retryable = !(error.is_builder() || error.is_redirect());
    let error = DomainError::ExternalServiceUnavailable(error.to_string());
    if retryable {
        Failure::Transient {
            error,
            retry_after: None,
        }
    } else {
        Failure::Fatal(error)
    }
}

/// Moves the verified file into place, replacing an older copy in one step.
///
/// Antivirus scanners briefly hold freshly written files, so sharing violations are
/// retried for a few seconds before giving up.
async fn replace_file(
    part_path: &Path,
    destination: &Path,
    cancellation: &CancellationToken,
) -> Result<()> {
    let mut delay = Duration::from_millis(100);
    let mut attempt = 1;
    loop {
        let error = match tokio::fs::rename(part_path, destination).await {
            Ok(()) => return Ok(()),
            Err(error) => error,
        };
        if !is_sharing_violation(&error) {
            let _ = tokio::fs::remove_file(part_path).await;
            return Err(DomainError::Io(error.to_string()));
        }
        if attempt >= RENAME_ATTEMPTS {
            let _ = tokio::fs::remove_file(part_path).await;
            return Err(DomainError::Io(format!(
                "{} is locked by another program (antivirus or a running game): {error}",
                destination.display()
            )));
        }
        tokio::select! {
            () = cancellation.cancelled() => return Err(cancelled()),
            () = tokio::time::sleep(delay) => {}
        }
        delay *= 2;
        attempt += 1;
    }
}

/// `ERROR_ACCESS_DENIED`, `ERROR_SHARING_VIOLATION` and `ERROR_LOCK_VIOLATION`.
fn is_sharing_violation(error: &std::io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// Runs a file operation on the partial file, retrying sharing violations for up to
/// `attempts` tries with short pauses; what still fails goes through [`part_failure`].
async fn unlocked<T, F, Fut>(
    part_path: &Path,
    attempts: u32,
    cancellation: &CancellationToken,
    mut operation: F,
) -> std::result::Result<T, Failure>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = std::io::Result<T>>,
{
    let mut delay = Duration::from_millis(100);
    let mut attempt = 1;
    loop {
        match operation().await {
            Ok(value) => return Ok(value),
            Err(error) if is_sharing_violation(&error) && attempt < attempts => {
                tokio::select! {
                    () = cancellation.cancelled() => return Err(Failure::Fatal(cancelled())),
                    () = tokio::time::sleep(delay) => {}
                }
                delay *= 2;
                attempt += 1;
            }
            Err(error) => return Err(part_failure(part_path, &error)),
        }
    }
}

/// A scanner holding the partial file is waited out by the next attempt; a denied
/// write or a full disk is final.
fn part_failure(part_path: &Path, error: &std::io::Error) -> Failure {
    match error.raw_os_error() {
        Some(32 | 33) if cfg!(windows) => Failure::Transient {
            error: DomainError::Io(format!(
                "{} is locked by another program (antivirus): {error}",
                part_path.display()
            )),
            retry_after: None,
        },
        // Usually missing write permission on the folder, so retrying for long only delays the answer.
        Some(5) if cfg!(windows) => Failure::Fatal(DomainError::Io(format!(
            "{}: access denied (no write permission, or locked by another program): {error}",
            part_path.display()
        ))),
        _ => Failure::Fatal(DomainError::Io(error.to_string())),
    }
}

fn cancelled() -> DomainError {
    DomainError::Conflict("download cancelled".into())
}

fn integrity_failure(request: &DownloadRequest, reason: impl Into<String>) -> DomainError {
    DomainError::IntegrityFailure {
        artifact: request.destination.display().to_string(),
        reason: reason.into(),
    }
}

fn request_headers(request: &DownloadRequest) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    for (name, value) in &request.headers {
        let name =
            HeaderName::from_bytes(name.as_bytes()).map_err(|error| DomainError::InvalidInput {
                field: "download.headers",
                reason: error.to_string(),
            })?;
        let mut value =
            HeaderValue::from_str(value).map_err(|error| DomainError::InvalidInput {
                field: "download.headers",
                reason: error.to_string(),
            })?;
        if request
            .sensitive_header_names
            .iter()
            .any(|sensitive| sensitive.eq_ignore_ascii_case(name.as_str()))
        {
            value.set_sensitive(true);
        }
        headers.insert(name, value);
    }
    Ok(headers)
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        sync::atomic::{AtomicUsize, Ordering},
        thread,
        time::Instant,
    };

    use chelauncher_core::{ExpectedHash, HashAlgorithm};
    use sha1::{Digest, Sha1};

    use super::*;

    /// What the test server does after answering one request.
    enum Reply {
        KeepAlive(Vec<u8>),
        Close(Vec<u8>),
        /// Goes silent without closing, like a frozen VPN link.
        Stall(Vec<u8>),
    }

    struct TestServer {
        base: String,
        requests: Arc<Mutex<Vec<String>>>,
        connections: Arc<AtomicUsize>,
    }

    impl TestServer {
        fn requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }
    }

    /// Serves each connection on its own thread; `reply` gets the request number and its
    /// lowercased head.
    fn serve(reply: impl Fn(usize, &str) -> Reply + Send + Sync + 'static) -> TestServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let connections = Arc::new(AtomicUsize::new(0));
        let reply = Arc::new(reply);
        let (seen, accepted) = (requests.clone(), connections.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { break };
                accepted.fetch_add(1, Ordering::SeqCst);
                let (reply, seen) = (reply.clone(), seen.clone());
                thread::spawn(move || handle(stream, &*reply, &seen));
            }
        });
        TestServer {
            base,
            requests,
            connections,
        }
    }

    fn handle(
        mut stream: TcpStream,
        reply: &impl Fn(usize, &str) -> Reply,
        seen: &Mutex<Vec<String>>,
    ) {
        loop {
            let mut head = Vec::new();
            let mut byte = [0_u8];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).unwrap_or(0) == 0 {
                    return;
                }
                head.push(byte[0]);
            }
            let head = String::from_utf8(head).unwrap().to_ascii_lowercase();
            let number = {
                let mut seen = seen.lock().unwrap();
                seen.push(head.clone());
                seen.len()
            };
            match reply(number, &head) {
                Reply::KeepAlive(bytes) => {
                    if stream.write_all(&bytes).is_err() {
                        return;
                    }
                }
                Reply::Close(bytes) => {
                    let _ = stream.write_all(&bytes);
                    return;
                }
                Reply::Stall(bytes) => {
                    let _ = stream.write_all(&bytes);
                    thread::sleep(Duration::from_secs(5));
                    return;
                }
            }
        }
    }

    fn content(length: usize) -> Vec<u8> {
        (0..length)
            .map(|index| u8::try_from(index % 251).unwrap())
            .collect()
    }

    /// The whole file, or its tail when the request asks for a range and `ranges` is set.
    fn file_response(content: &[u8], head: &str, ranges: bool) -> Vec<u8> {
        file_response_with(content, head, ranges, "etag: \"v1\"\r\n")
    }

    const AZURE_LAST_MODIFIED: &str = "tue, 03 dec 2024 10:24:35 gmt";

    /// Like Mojang's hosts: an unquoted `ETag`, and the whole file for any `If-Range`.
    fn azure_response(content: &[u8], head: &str) -> Vec<u8> {
        let validators =
            format!("etag: 0x8DD1384AF4AC9E1\r\nlast-modified: {AZURE_LAST_MODIFIED}\r\n");
        file_response_with(content, head, !head.contains("\r\nif-range:"), &validators)
    }

    fn file_response_with(content: &[u8], head: &str, ranges: bool, validators: &str) -> Vec<u8> {
        let offset = head
            .lines()
            .find_map(|line| line.strip_prefix("range: bytes="))
            .and_then(|value| value.strip_suffix('-')?.parse::<usize>().ok())
            .filter(|_| ranges);
        let mut response = match offset {
            Some(offset) => format!(
                "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes {offset}-{}/{}\r\ncontent-length: {}\r\n{validators}connection: close\r\n\r\n",
                content.len() - 1,
                content.len(),
                content.len() - offset
            ),
            None => format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n{validators}connection: close\r\n\r\n",
                content.len()
            ),
        }
        .into_bytes();
        response.extend_from_slice(&content[offset.unwrap_or(0)..]);
        response
    }

    fn status_response(status: &str, extra_headers: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 {status}\r\n{extra_headers}content-length: 0\r\nconnection: close\r\n\r\n"
        )
        .into_bytes()
    }

    fn request(
        server: &TestServer,
        name: &str,
        destination: PathBuf,
        content: &[u8],
    ) -> DownloadRequest {
        DownloadRequest {
            url: Url::parse(&format!("{}{name}", server.base)).unwrap(),
            destination,
            expected_size: Some(content.len() as u64),
            expected_hash: Some(ExpectedHash {
                algorithm: HashAlgorithm::Sha1,
                value: hex::encode(Sha1::digest(content)),
            }),
            headers: BTreeMap::new(),
            sensitive_header_names: Vec::new(),
        }
    }

    #[test]
    fn background_downloads_share_locks_but_not_launch_counters() {
        let launch = manager();
        let background = launch.separate_progress();
        let file = Path::new("shared.jar");
        let lock = launch.destination_lock(file);
        assert!(Arc::ptr_eq(&lock, &background.destination_lock(file)));
        background.activity().received(40);
        background.plan(2);
        assert_eq!(launch.activity().snapshot().bytes_received, 0);
        assert_eq!(launch.activity().snapshot().files_planned, 0);
        assert_eq!(background.activity().snapshot().bytes_received, 40);
    }

    fn manager() -> HttpDownloadManager {
        HttpDownloadManager::with_timing(Duration::from_millis(500), Duration::from_millis(10))
            .unwrap()
    }

    #[tokio::test]
    async fn center_pauses_and_throttles_concurrent_http_transfers_together() {
        tokio::time::timeout(Duration::from_secs(30), async {
            let data = content(32 * 1024);
            let payload = data.clone();
            let server = serve(move |_, head| Reply::Close(file_response(&payload, head, true)));
            let temp = tempfile::tempdir().unwrap();
            let launch = HttpDownloadManager::new().unwrap();
            let background = launch.separate_progress();
            let center = launch.center();
            center.configure(None, Some(true), Some(128));
            let mut jobs = tokio::task::JoinSet::new();
            for index in 0..8 {
                let name = format!("file-{index}.jar");
                let request = request(&server, &name, temp.path().join(&name), &data);
                let manager = if index % 2 == 0 { &launch } else { &background }.clone();
                jobs.spawn(async move {
                    manager
                        .download(&request, CancellationToken::new())
                        .await
                        .unwrap()
                });
            }
            while center.snapshot().count < 8 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let queue = center.snapshot();
            assert!(queue.paused && queue.rows.iter().all(|r| r.bytes == 0));
            assert!(server.requests().is_empty());
            let held = queue.rows[0].id;
            center.configure(Some(held), Some(true), None);
            let start = Instant::now();
            center.configure(None, Some(false), None);
            let open = center.snapshot();
            assert_eq!(
                open.rows.iter().filter(|r| !r.waiting && !r.paused).count(),
                6
            );
            let mut speed_seen = false;
            while center.snapshot().count > 1 {
                speed_seen |= center.snapshot().per_second > 0;
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            let last = center.snapshot();
            assert_eq!(last.completed.len(), 7);
            assert!(last.rows[0].paused && last.rows[0].bytes == 0);
            assert!(speed_seen);
            // 224 KiB at a single 128 KiB/s limit takes 1.75 s, less one quantum.
            assert!(start.elapsed() >= Duration::from_millis(1600));
            center.configure(Some(held), Some(false), None);
            while let Some(done) = jobs.join_next().await {
                assert_eq!(std::fs::read(done.unwrap()).unwrap(), data);
            }
            let finished = center.snapshot();
            assert_eq!(finished.count, 0);
            assert_eq!(finished.completed.len(), 8);
            assert_eq!(server.requests().len(), 8);
        })
        .await
        .expect("transfer queue did not release all jobs");
    }

    #[test]
    fn retry_delays_grow_exponentially_up_to_a_cap() {
        let downloads = HttpDownloadManager::new().unwrap();
        let delays = (1..=6)
            .map(|failures| downloads.retry_delay(failures))
            .collect::<Vec<_>>();
        assert_eq!(
            delays,
            [500, 1000, 2000, 4000, 8000, 8000].map(Duration::from_millis)
        );
    }

    /// Cuts the answer after its head and the first `body` bytes of its body.
    fn cut(response: &[u8], body: usize) -> Vec<u8> {
        let head_length = response
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .unwrap()
            + 4;
        response[..head_length + body].to_vec()
    }

    #[tokio::test]
    async fn interrupted_and_stalled_transfers_resume_where_they_stopped() {
        let content = content(96 * 1024);
        for azure in [false, true] {
            let body = content.clone();
            let server = serve(move |number, head| {
                let response = if azure {
                    azure_response(&body, head)
                } else {
                    file_response(&body, head, true)
                };
                match number {
                    1 => Reply::Close(cut(&response, 32 * 1024)),
                    2 => Reply::Stall(cut(&response, 32 * 1024)),
                    _ => Reply::Close(response),
                }
            });
            let temp = tempfile::tempdir().unwrap();
            let destination = temp.path().join("client.jar");
            let downloads = manager();
            let started = Instant::now();

            downloads
                .download(
                    &request(&server, "client.jar", destination.clone(), &content),
                    CancellationToken::new(),
                )
                .await
                .unwrap();

            assert_eq!(std::fs::read(&destination).unwrap(), content);
            assert!(!part_path(&destination).exists());
            // The frozen answer is given up after the idle timeout, not a total deadline.
            assert!(started.elapsed() < Duration::from_secs(4));
            let requests = server.requests();
            assert_eq!(requests.len(), 3);
            assert!(!requests[0].contains("range:"));
            assert!(requests[1].contains("range: bytes=32768-\r\n"));
            assert!(requests[2].contains("range: bytes=65536-\r\n"));
            // The known hash checks the continued file, so no server can refuse to continue it.
            assert!(
                requests
                    .iter()
                    .all(|request| !request.contains("if-range:"))
            );
            // Every byte crossed the network once, and the file counts once.
            let counters = downloads.activity().snapshot();
            assert_eq!(counters.bytes_received, content.len() as u64);
            assert_eq!(counters.files_done, 1);
        }
    }

    #[tokio::test]
    async fn without_a_hash_a_resume_is_guarded_by_a_strong_validator() {
        let content = content(96 * 1024);
        for azure in [false, true] {
            let body = content.clone();
            let server = serve(move |number, head| {
                let response = if azure {
                    azure_response(&body, head)
                } else {
                    file_response(&body, head, true)
                };
                if number < 3 {
                    Reply::Close(cut(&response, 32 * 1024))
                } else {
                    Reply::Close(response)
                }
            });
            let temp = tempfile::tempdir().unwrap();
            let destination = temp.path().join("mod.jar");
            let downloads = manager();
            let mut request = request(&server, "mod.jar", destination.clone(), &content);
            request.expected_hash = None;

            downloads
                .download(&request, CancellationToken::new())
                .await
                .unwrap();

            assert_eq!(std::fs::read(&destination).unwrap(), content);
            let requests = server.requests();
            assert_eq!(requests.len(), 3);
            assert!(requests[1].contains("range: bytes=32768-\r\n"));
            let received = downloads.activity().snapshot().bytes_received;
            if azure {
                // The unquoted tag is not trusted. The date was ignored as well, so the second
                // cut answer started over, and then a bare range continued the file.
                let if_range = format!("if-range: {AZURE_LAST_MODIFIED}\r\n");
                assert!(requests[1].contains(&if_range));
                assert!(requests[2].contains("range: bytes=32768-\r\n"));
                assert!(!requests[2].contains("if-range:"));
                assert_eq!(received, content.len() as u64 + 32 * 1024);
            } else {
                assert!(requests[1].contains("if-range: \"v1\"\r\n"));
                assert!(requests[2].contains("range: bytes=65536-\r\n"));
                assert_eq!(received, content.len() as u64);
            }
        }
    }

    #[tokio::test]
    async fn a_file_changed_behind_an_ignored_if_range_is_fetched_again() {
        let old = content(8 * 1024);
        let new: Vec<u8> = old.iter().map(|byte| byte ^ 0xFF).collect();
        let (old_body, new_body) = (old, new.clone());
        let server = serve(move |number, head| match number {
            1 => Reply::Close(cut(&azure_response(&old_body, head), 1024)),
            // Ignores `If-Range` and sends the whole old file again, cut.
            2 => Reply::Close(cut(&azure_response(&old_body, head), 2048)),
            // Meanwhile the file was replaced: a newer date comes with the continued body.
            3 => Reply::Close(file_response_with(
                &new_body,
                head,
                true,
                "last-modified: wed, 04 dec 2024 10:24:35 gmt\r\n",
            )),
            _ => Reply::Close(azure_response(&new_body, head)),
        });
        let temp = tempfile::tempdir().unwrap();
        let destination = temp.path().join("changed.jar");
        let mut request = request(&server, "changed.jar", destination.clone(), &new);
        request.expected_hash = None;

        manager()
            .download(&request, CancellationToken::new())
            .await
            .unwrap();

        assert_eq!(std::fs::read(&destination).unwrap(), new);
        let requests = server.requests();
        assert_eq!(requests.len(), 4);
        assert!(requests[2].contains("range: bytes=2048-\r\n"));
        // The continued body was refused, and the file was fetched from zero.
        assert!(!requests[3].contains("range:"));
    }

    #[tokio::test]
    async fn server_errors_are_retried_but_missing_files_are_not() {
        let content = content(1024);
        let body = content.clone();
        let server = serve(move |number, head| {
            if head.starts_with("get /missing.jar") {
                return Reply::Close(status_response("404 Not Found", ""));
            }
            if head.starts_with("get /broken.jar") {
                return Reply::Close(status_response("500 Internal Server Error", ""));
            }
            match number {
                1 => Reply::Close(status_response(
                    "503 Service Unavailable",
                    "retry-after: 0\r\n",
                )),
                2 => Reply::Close(status_response("429 Too Many Requests", "")),
                _ => Reply::Close(file_response(&body, head, true)),
            }
        });
        let temp = tempfile::tempdir().unwrap();
        let downloads = manager();

        let destination = temp.path().join("busy.jar");
        downloads
            .download(
                &request(&server, "busy.jar", destination.clone(), &content),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), content);
        assert_eq!(server.requests().len(), 3);

        let missing = downloads
            .download(
                &request(
                    &server,
                    "missing.jar",
                    temp.path().join("missing.jar"),
                    &content,
                ),
                CancellationToken::new(),
            )
            .await;
        assert!(matches!(
            missing,
            Err(DomainError::ExternalServiceUnavailable(_))
        ));
        assert_eq!(server.requests().len(), 4);

        let broken = downloads
            .download(
                &request(
                    &server,
                    "broken.jar",
                    temp.path().join("broken.jar"),
                    &content,
                ),
                CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(&broken, Err(DomainError::ExternalServiceUnavailable(message)) if message.contains("after 6 attempts")),
            "{broken:?}"
        );
        assert_eq!(server.requests().len(), 10);
    }

    #[tokio::test]
    async fn a_wrong_partial_file_is_downloaded_again_from_zero() {
        let content = content(4096);
        let body = content.clone();
        let server = serve(move |_, head| {
            let ranges = !head.starts_with("get /ignores-range.jar");
            Reply::Close(file_response(&body, head, ranges))
        });
        let temp = tempfile::tempdir().unwrap();
        let downloads = manager();

        for name in ["resumes.jar", "ignores-range.jar"] {
            let destination = temp.path().join(name);
            // Left behind by an earlier run that fetched another version of the file.
            std::fs::write(part_path(&destination), vec![0xAA; 1000]).unwrap();
            downloads
                .download(
                    &request(&server, name, destination.clone(), &content),
                    CancellationToken::new(),
                )
                .await
                .unwrap();
            assert_eq!(std::fs::read(&destination).unwrap(), content);
        }

        let requests = server.requests();
        assert_eq!(requests.len(), 3);
        // The continued file failed the hash check and was fetched again without a range.
        assert!(requests[0].contains("range: bytes=1000-\r\n"));
        assert!(!requests[1].contains("range:"));
        // A whole answer to a range request replaces the partial file.
        assert!(requests[2].contains("range: bytes=1000-\r\n"));
    }

    #[tokio::test]
    async fn concurrent_requests_for_one_file_download_it_once() {
        let content = content(64 * 1024);
        let body = content.clone();
        let server = serve(move |_, head| {
            thread::sleep(Duration::from_millis(100));
            Reply::Close(file_response(&body, head, true))
        });
        let temp = tempfile::tempdir().unwrap();
        let destination = temp.path().join("shared.jar");
        let downloads = manager();
        let other = downloads.clone();
        let request = request(&server, "shared.jar", destination.clone(), &content);

        let (first, second) = tokio::join!(
            downloads.download(&request, CancellationToken::new()),
            other.download(&request, CancellationToken::new()),
        );

        assert_eq!(first.unwrap(), destination);
        assert_eq!(second.unwrap(), destination);
        assert_eq!(std::fs::read(&destination).unwrap(), content);
        assert_eq!(server.requests().len(), 1);
        assert_eq!(downloads.activity().snapshot().files_done, 2);
    }

    #[tokio::test]
    async fn authenticated_downloads_share_connections_and_stay_on_the_host() {
        let content = content(512);
        let body = content.clone();
        let server = serve(move |_, head| {
            let redirect = |location: &str| {
                format!("HTTP/1.1 302 Found\r\nlocation: {location}\r\ncontent-length: 0\r\n\r\n")
                    .into_bytes()
            };
            match head.split_whitespace().nth(1).unwrap_or_default() {
                "/moved.jar" => Reply::KeepAlive(redirect("/a.jar")),
                "/elsewhere.jar" => Reply::KeepAlive(redirect("http://localhost:1/a.jar")),
                _ => {
                    let mut response =
                        format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n", body.len())
                            .into_bytes();
                    response.extend_from_slice(&body);
                    Reply::KeepAlive(response)
                }
            }
        });
        let temp = tempfile::tempdir().unwrap();
        let downloads = manager();
        let authenticated = |name: &str| {
            let mut request = request(&server, name, temp.path().join(name), &content);
            request.headers.insert("x-api-key".into(), "secret".into());
            request.sensitive_header_names = vec!["x-api-key".into()];
            request
        };

        for name in ["a.jar", "b.jar", "moved.jar"] {
            downloads
                .download(&authenticated(name), CancellationToken::new())
                .await
                .unwrap();
        }
        // Same-host redirects are followed with the key, all over one kept-alive connection.
        let requests = server.requests();
        assert_eq!(requests.len(), 4);
        assert!(
            requests
                .iter()
                .all(|request| request.contains("x-api-key: secret\r\n"))
        );
        assert_eq!(server.connections.load(Ordering::SeqCst), 1);

        let elsewhere = downloads
            .download(&authenticated("elsewhere.jar"), CancellationToken::new())
            .await;
        assert!(matches!(
            elsewhere,
            Err(DomainError::IntegrityFailure { .. })
        ));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_briefly_locked_destination_is_replaced_after_retrying() {
        use std::os::windows::fs::OpenOptionsExt;

        let content = content(2048);
        let body = content.clone();
        let server = serve(move |_, head| Reply::Close(file_response(&body, head, true)));
        let temp = tempfile::tempdir().unwrap();
        let destination = temp.path().join("locked.jar");
        std::fs::write(&destination, b"old").unwrap();
        // Like an antivirus scan: others may read the file but neither replace nor delete it.
        let scanner = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&destination)
            .unwrap();
        let release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(400));
            drop(scanner);
        });

        manager()
            .download(
                &request(&server, "locked.jar", destination.clone(), &content),
                CancellationToken::new(),
            )
            .await
            .unwrap();

        release.join().unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), content);
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_partial_file_is_retried_but_a_full_disk_is_not() {
        let part = Path::new("client.jar.part");
        for code in [32, 33] {
            let error = std::io::Error::from_raw_os_error(code);
            assert!(matches!(
                part_failure(part, &error),
                Failure::Transient {
                    error: DomainError::Io(_),
                    ..
                }
            ));
        }
        // ERROR_ACCESS_DENIED: usually a folder without write permission, not a scanner.
        assert!(matches!(
            part_failure(part, &std::io::Error::from_raw_os_error(5)),
            Failure::Fatal(DomainError::Io(message)) if message.contains("access denied")
        ));
        // ERROR_HANDLE_DISK_FULL and ERROR_DISK_FULL.
        for code in [39, 112] {
            let error = std::io::Error::from_raw_os_error(code);
            assert!(matches!(
                part_failure(part, &error),
                Failure::Fatal(DomainError::Io(_))
            ));
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_briefly_locked_complete_file_is_waited_for_instead_of_fetched_again() {
        let part = Path::new("client.jar.part");
        let cancellation = CancellationToken::new();
        let mut calls = 0;
        let matched = unlocked(part, RENAME_ATTEMPTS, &cancellation, || {
            calls += 1;
            let locked = calls < 3;
            async move {
                if locked {
                    Err(std::io::Error::from_raw_os_error(32))
                } else {
                    Ok(true)
                }
            }
        })
        .await;
        assert!(matches!(matched, Ok(true)));
        assert_eq!(calls, 3);

        let mut calls = 0;
        let denied = unlocked(part, OPEN_ATTEMPTS, &cancellation, || {
            calls += 1;
            async { Err::<(), _>(std::io::Error::from_raw_os_error(5)) }
        })
        .await;
        assert!(matches!(denied, Err(Failure::Fatal(DomainError::Io(_)))));
        assert_eq!(calls, OPEN_ATTEMPTS);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_locked_partial_file_is_kept_and_continued_once_released() {
        use std::os::windows::fs::OpenOptionsExt;

        let content = content(4096);
        let body = content.clone();
        let server = serve(move |_, head| Reply::Close(file_response(&body, head, true)));
        let temp = tempfile::tempdir().unwrap();
        let destination = temp.path().join("locked.jar");
        let part = part_path(&destination);
        std::fs::write(&part, &content[..1000]).unwrap();
        // Like an antivirus scan of the partial file left by the previous attempt.
        let lock = || {
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&part)
                .unwrap()
        };
        let request = request(&server, "locked.jar", destination.clone(), &content);

        let scanner = lock();
        let locked = manager().download(&request, CancellationToken::new()).await;
        drop(scanner);
        assert!(
            matches!(&locked, Err(DomainError::Io(message)) if message.contains("locked")),
            "{locked:?}"
        );
        assert_eq!(std::fs::read(&part).unwrap(), &content[..1000]);

        let scanner = lock();
        let release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            drop(scanner);
        });
        HttpDownloadManager::with_timing(Duration::from_millis(500), Duration::from_millis(100))
            .unwrap()
            .download(&request, CancellationToken::new())
            .await
            .unwrap();

        release.join().unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), content);
        assert!(
            server
                .requests()
                .iter()
                .all(|request| request.contains("range: bytes=1000-\r\n"))
        );
    }
}
