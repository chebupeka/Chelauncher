use super::{Entry, invalid, io_error};
use chelauncher_domain::{DomainError, Result};
use chelauncher_platform::{SharedClient, transfers::TransferCenter};
use sha1::{Digest as _, Sha1};
use sha2::{Digest, Sha512};
use std::sync::Arc;
use std::{path::Path, time::Duration};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;
use url::Url;

fn allowed(url: &Url, redirect: bool) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && (matches!(
            url.host_str(),
            Some("cdn.modrinth.com" | "github.com" | "raw.githubusercontent.com" | "gitlab.com")
        ) || redirect
            && matches!(
                url.host_str(),
                Some("objects.githubusercontent.com" | "release-assets.githubusercontent.com")
            ))
}
pub(super) fn client() -> Result<SharedClient> {
    SharedClient::new(|b| {
        b.user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(12))
            .read_timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 5 || !allowed(attempt.url(), true) {
                    attempt.stop()
                } else {
                    attempt.follow()
                }
            }))
    })
}

pub(super) fn identity(url: &Url) -> Option<(String, String)> {
    if url.host_str() != Some("cdn.modrinth.com") {
        return None;
    }
    let parts = url.path_segments()?.collect::<Vec<_>>();
    match parts.as_slice() {
        ["data", project, "versions", version, _]
            if [project, version]
                .iter()
                .all(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric())) =>
        {
            Some((project.to_string(), version.to_string()))
        }
        _ => None,
    }
}

pub(super) async fn get(
    client: &SharedClient,
    center: &Arc<TransferCenter>,
    f: &Entry,
    game: &Path,
) -> Result<(String, Option<(String, String)>)> {
    let dest = game.join(&f.path);
    tokio::fs::create_dir_all(dest.parent().ok_or_else(|| invalid("Некорректный путь."))?)
        .await
        .map_err(io_error)?;
    let mut reason = "Нет разрешённых HTTPS-ссылок.".to_owned();
    for raw in &f.downloads {
        let Ok(url) = Url::parse(raw) else { continue };
        if !allowed(&url, false) {
            continue;
        }
        match fetch(client, center, &url, f, &dest).await {
            Ok(()) => return Ok((f.path.clone(), identity(&url))),
            Err(error) => reason = error.to_string(),
        }
    }
    Err(DomainError::IntegrityFailure {
        artifact: f.path.clone(),
        reason,
    })
}

async fn fetch(
    client: &SharedClient,
    center: &Arc<TransferCenter>,
    url: &Url,
    f: &Entry,
    dest: &Path,
) -> Result<()> {
    let cancel = CancellationToken::new();
    let mut slot = center.enqueue(dest, Some(f.file_size));
    if !slot.allow(0, &cancel).await {
        return Err(invalid("Загрузка отменена."));
    }
    let fail =
        |e: reqwest::Error| DomainError::ExternalServiceUnavailable(e.without_url().to_string());
    let mut response = client
        .current()
        .get(url.clone())
        .send()
        .await
        .map_err(fail)?
        .error_for_status()
        .map_err(fail)?;
    if !response.status().is_success()
        || response.content_length().is_some_and(|n| n != f.file_size)
    {
        return Err(invalid(
            "Сервер вернул неверный размер или перенаправление.",
        ));
    }
    let mut file = tokio::fs::File::create(dest).await.map_err(io_error)?;
    let mut length = 0;
    let (mut sha1, mut sha512) = (Sha1::new(), Sha512::new());
    while let Some(bytes) = response.chunk().await.map_err(fail)? {
        length += bytes.len() as u64;
        if length > f.file_size {
            return Err(invalid("Получено слишком много данных."));
        }
        sha1.update(&bytes);
        sha512.update(&bytes);
        for piece in bytes.chunks(slot.quantum()) {
            if !slot.allow(piece.len() as u64, &cancel).await {
                return Err(invalid("Загрузка отменена."));
            }
            file.write_all(piece).await.map_err(io_error)?;
            slot.received(piece.len() as u64);
        }
    }
    file.flush().await.map_err(io_error)?;
    if length != f.file_size
        || !hex::encode(sha1.finalize()).eq_ignore_ascii_case(&f.hashes.sha1)
        || !hex::encode(sha512.finalize()).eq_ignore_ascii_case(&f.hashes.sha512)
    {
        return Err(invalid("Файл не прошёл проверку размера и SHA-1/SHA-512."));
    }
    slot.complete();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_public_pack_hosts() {
        for raw in [
            "https://cdn.modrinth.com.bad.net/a",
            "http://cdn.modrinth.com/a",
            "https://127.0.0.1/x",
            "https://github.com:9090/x",
            "https://user@github.com/x",
        ] {
            assert!(!allowed(&Url::parse(raw).unwrap(), true));
        }
        let url = Url::parse("https://cdn.modrinth.com/data/aaa/versions/bbb/test.jar").unwrap();
        assert!(allowed(&url, false));
        assert_eq!(identity(&url), Some(("aaa".into(), "bbb".into())));
    }
}
