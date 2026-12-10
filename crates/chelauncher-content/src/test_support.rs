use crate::{CurseForgeApiKey, CurseForgeProvider};
use serde_json::Value;
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

pub(crate) struct MockApi {
    running: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
    address: String,
    requests: Arc<Mutex<Vec<(String, Value)>>>,
}

impl MockApi {
    /// Bodies of the requests that reached `path`, in order; `Null` for a request without one.
    pub(crate) fn requests(&self, path: &str) -> Vec<Value> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(seen, _)| seen == path)
            .map(|(_, body)| body.clone())
            .collect()
    }

    /// Modrinth on this server, under /mr/.
    pub(crate) fn modrinth(&self) -> Arc<crate::ModrinthProvider> {
        Arc::new(
            crate::ModrinthProvider::with_base(&format!("http://{}/mr/", self.address)).unwrap(),
        )
    }
}

impl Drop for MockApi {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        let result = self.thread.take().unwrap().join();
        if !thread::panicking() {
            result.unwrap();
        }
    }
}

pub(crate) fn mock_api(routes: HashMap<String, Value>) -> (MockApi, Arc<CurseForgeProvider>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let running = Arc::new(AtomicBool::new(true));
    let active = running.clone();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let journal = requests.clone();
    let thread = thread::spawn(move || {
        while active.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut socket, _)) => {
                    socket.set_nonblocking(false).unwrap();
                    socket
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") && request.len() < 65536 {
                        let mut byte = [0_u8];
                        if socket.read(&mut byte).unwrap_or(0) == 0 {
                            break;
                        }
                        request.push(byte[0]);
                    }
                    let request = String::from_utf8(request).unwrap();
                    if request.is_empty() {
                        continue;
                    }
                    let path = request
                        .split_whitespace()
                        .nth(1)
                        .unwrap()
                        .split('?')
                        .next()
                        .unwrap();
                    // Only CurseForge routes carry the key; Modrinth mocks live under /mr/.
                    if path.starts_with("/v1/") {
                        assert!(
                            request
                                .to_ascii_lowercase()
                                .contains("x-api-key: test-key\r\n")
                        );
                    }
                    // Batch lookups are POSTs; an unread body would reset the connection on close.
                    let length = request
                        .lines()
                        .filter_map(|line| line.split_once(':'))
                        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    let mut body = vec![0_u8; length];
                    let _ = socket.read_exact(&mut body);
                    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                    if path == "/v1/mods" {
                        assert!(request.starts_with("POST "));
                        assert!(body["modIds"].as_array().is_some_and(|ids| !ids.is_empty()));
                    }
                    let index = {
                        let mut journal = journal.lock().unwrap();
                        let index = journal.iter().filter(|(seen, _)| seen == path).count();
                        journal.push((path.to_owned(), body));
                        index
                    };
                    let answer = routes.get(path).map(|route| {
                        match route.get("$answers").and_then(Value::as_array) {
                            Some(answers) => answers.get(index).or(answers.last()).unwrap(),
                            None => route,
                        }
                    });
                    let (status, body) = match answer {
                        Some(answer) => match answer.get("$status").and_then(Value::as_u64) {
                            Some(status) => (status, "{}".into()),
                            None => (200, answer.to_string()),
                        },
                        None => (404, "{}".into()),
                    };
                    let response = format!(
                        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(response.as_bytes());
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(error) => panic!("mock server failed: {error}"),
            }
        }
    });
    let provider = CurseForgeProvider::with_test_base(&format!("http://{address}/v1/"));
    (
        MockApi {
            running,
            thread: Some(thread),
            address: address.to_string(),
            requests,
        },
        Arc::new(provider),
    )
}

/// Both catalogs on the same mock server: `CurseForge` under /v1/, Modrinth under /mr/.
pub(crate) fn mock_sources(
    routes: HashMap<String, Value>,
) -> (MockApi, Arc<CurseForgeProvider>, crate::ContentSources) {
    let (api, curseforge) = mock_api(routes);
    let sources = crate::ContentSources::new(Some(curseforge.clone()), api.modrinth());
    (api, curseforge, sources)
}

/// A `CurseForge` that takes connections and never answers, like a site lost behind a block;
/// the counter tells how many connections it took.
pub(crate) fn silent_curseforge() -> (Arc<AtomicUsize>, Arc<CurseForgeProvider>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let connections = Arc::new(AtomicUsize::new(0));
    let counter = connections.clone();
    thread::spawn(move || {
        let mut held = Vec::new();
        for socket in listener.incoming() {
            counter.fetch_add(1, Ordering::SeqCst);
            held.push(socket);
        }
    });
    let provider = CurseForgeProvider::with_test_base(&format!("http://{address}/v1/"));
    (connections, Arc::new(provider))
}

/// A route that answers its requests in turn, repeating the last answer.
pub(crate) fn answers(answers: &[Value]) -> Value {
    serde_json::json!({ "$answers": answers })
}

/// An answer that is only this HTTP status, such as a 503 from an overloaded site.
pub(crate) fn failure(status: u16) -> Value {
    serde_json::json!({ "$status": status })
}

pub(crate) fn raw_file(project: u64, id: u64, name: &str) -> Value {
    serde_json::json!({ "id": id, "modId": project, "isAvailable": true, "displayName": name, "fileName": name, "releaseType": 1, "fileLength": 3, "downloadUrl": format!("https://edge.forgecdn.net/files/{id}/0/{name}"), "gameVersions": ["1.20.1", "Fabric"], "dependencies": [] })
}

/// What the batch project lookup (POST /v1/mods) answers for the given ids, names and classes.
pub(crate) fn project_summaries(projects: &[(u64, &str, u32)]) -> Value {
    let data = projects
        .iter()
        .map(|(id, name, class)| {
            serde_json::json!({ "id": id, "name": name, "slug": name.to_lowercase(), "summary": "", "classId": class })
        })
        .collect::<Vec<_>>();
    serde_json::json!({ "data": data })
}

pub(crate) fn test_key() -> CurseForgeApiKey {
    CurseForgeApiKey::new("test-key").unwrap()
}
