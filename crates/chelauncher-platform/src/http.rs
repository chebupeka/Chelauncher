use std::time::Duration;

use reqwest::{RequestBuilder, Response};
use tokio_util::sync::CancellationToken;

const ATTEMPTS: u32 = 4;
const BACKOFF: Duration = Duration::from_millis(400);

#[derive(Debug)]
pub enum SendError {
    Cancelled,
    Failed(reqwest::Error),
}

/// Sends a request, retrying when the connection fails before the request was sent.
///
/// Some networks drop a share of TLS handshakes; without this every one-off API
/// call is a coin toss. Only connection failures are retried, so a request that
/// reached the server is never sent twice. Bodies that cannot be cloned are sent once.
pub async fn send_with_retry(
    request: RequestBuilder,
    cancellation: &CancellationToken,
) -> Result<Response, SendError> {
    let mut attempt = 1;
    loop {
        let Some(current) = (attempt < ATTEMPTS).then(|| request.try_clone()).flatten() else {
            return send_once(request, cancellation).await;
        };
        match send_once(current, cancellation).await {
            Err(SendError::Failed(error)) if error.is_connect() => {
                tracing::debug!(%error, attempt, "connection failed; retrying");
                tokio::select! {
                    () = cancellation.cancelled() => return Err(SendError::Cancelled),
                    () = tokio::time::sleep(BACKOFF * attempt) => {}
                }
                attempt += 1;
            }
            result => return result,
        }
    }
}

async fn send_once(
    request: RequestBuilder,
    cancellation: &CancellationToken,
) -> Result<Response, SendError> {
    tokio::select! {
        () = cancellation.cancelled() => Err(SendError::Cancelled),
        response = request.send() => response.map_err(SendError::Failed),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };

    use super::*;

    /// Accepts connections; the first `drops` are closed after the request arrived.
    fn server(drops: usize) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        let seen = Arc::new(AtomicUsize::new(0));
        let counter = seen.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut buffer = [0_u8; 1024];
                let _ = stream.read(&mut buffer);
                if counter.fetch_add(1, Ordering::SeqCst) < drops {
                    continue;
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok",
                );
            }
        });
        (address, seen)
    }

    #[test]
    fn only_connection_errors_are_retried() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let client = reqwest::Client::builder().no_proxy().build().unwrap();
            // A port nobody listens on fails to connect every time.
            let closed = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/", closed.local_addr().unwrap());
            drop(closed);
            let started = std::time::Instant::now();
            let result = send_with_retry(client.get(&url), &CancellationToken::new()).await;
            assert!(matches!(result, Err(SendError::Failed(error)) if error.is_connect()));
            // Three pauses of 400, 800 and 1200 ms prove all four attempts ran.
            assert!(started.elapsed() >= Duration::from_millis(2_400));

            let cancellation = CancellationToken::new();
            cancellation.cancel();
            assert!(matches!(
                send_with_retry(client.get(&url), &cancellation).await,
                Err(SendError::Cancelled)
            ));

            let (url, seen) = server(0);
            let response = send_with_retry(client.get(&url), &CancellationToken::new())
                .await
                .unwrap();
            assert_eq!(response.status(), 200);
            assert_eq!(seen.load(Ordering::SeqCst), 1);

            // The server saw this request, so it must not be repeated.
            let (url, seen) = server(1);
            assert!(
                send_with_retry(client.post(&url), &CancellationToken::new())
                    .await
                    .is_err()
            );
            assert_eq!(seen.load(Ordering::SeqCst), 1);
        });
    }
}
