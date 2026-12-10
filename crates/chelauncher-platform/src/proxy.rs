//! HTTP clients that follow the system proxy while the launcher runs.
//!
//! reqwest reads the Windows proxy settings once, when a client is built. Without rebuilding,
//! turning a VPN app (v2rayN, Clash, Hiddify) on or off breaks every request until a restart.

use std::{
    ffi::OsString,
    fmt,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use chelauncher_domain::{DomainError, Result};
use reqwest::{Client, ClientBuilder, NoProxy, Proxy};

/// How long proxy settings may stay stale; checking them costs a few registry reads.
const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
/// Proxy variables reqwest reads from the environment.
const PROXY_VARIABLES: [&str; 4] = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"];

type Configure = dyn Fn(ClientBuilder) -> ClientBuilder + Send + Sync;
type SnapshotSource = dyn Fn() -> ProxySnapshot + Send + Sync;

/// A `reqwest::Client` rebuilt with the same configuration when the system proxy changes.
///
/// Clones share one client. Requests already sent keep the client they started with.
#[derive(Clone)]
pub struct SharedClient {
    inner: Arc<Inner>,
}

struct Inner {
    configure: Box<Configure>,
    source: Box<SnapshotSource>,
    interval: Duration,
    state: Mutex<State>,
}

struct State {
    snapshot: ProxySnapshot,
    checked: Instant,
    client: Client,
}

impl SharedClient {
    /// `configure` gets a builder with the proxy already chosen and adds everything else.
    /// It runs again for every rebuild, so the whole configuration must live inside it.
    pub fn new(
        configure: impl Fn(ClientBuilder) -> ClientBuilder + Send + Sync + 'static,
    ) -> Result<Self> {
        Self::with_source(configure, ProxySnapshot::read, REFRESH_INTERVAL)
    }

    fn with_source(
        configure: impl Fn(ClientBuilder) -> ClientBuilder + Send + Sync + 'static,
        source: impl Fn() -> ProxySnapshot + Send + Sync + 'static,
        interval: Duration,
    ) -> Result<Self> {
        let configure: Box<Configure> = Box::new(configure);
        let snapshot = source();
        let client = build(&*configure, &snapshot)
            .map_err(|error| DomainError::Internal(error.to_string()))?;
        Ok(Self {
            inner: Arc::new(Inner {
                configure,
                source: Box::new(source),
                interval,
                state: Mutex::new(State {
                    snapshot,
                    checked: Instant::now(),
                    client,
                }),
            }),
        })
    }

    /// The client for the current proxy settings; a cheap handle, take one per request.
    pub fn current(&self) -> Client {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if state.checked.elapsed() >= self.inner.interval {
            state.checked = Instant::now();
            let snapshot = (self.inner.source)();
            if snapshot != state.snapshot {
                match build(&*self.inner.configure, &snapshot) {
                    Ok(client) => {
                        tracing::debug!("system proxy settings changed; HTTP client rebuilt");
                        state.client = client;
                        state.snapshot = snapshot;
                    }
                    // The snapshot stays old, so the next check tries again.
                    Err(error) => {
                        tracing::warn!(%error, "cannot rebuild HTTP client for new proxy settings");
                    }
                }
            }
        }
        state.client.clone()
    }
}

impl fmt::Debug for SharedClient {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SharedClient")
            .finish_non_exhaustive()
    }
}

fn build(configure: &Configure, snapshot: &ProxySnapshot) -> reqwest::Result<Client> {
    warn_about_pac(snapshot);
    configure(snapshot.builder()).build()
}

/// The settings that decide where requests go; compared to notice a change.
#[derive(Clone, Default, PartialEq, Eq)]
struct ProxySnapshot {
    enabled: bool,
    server: Option<String>,
    overrides: Option<String>,
    auto_config_url: Option<String>,
    /// Proxy variables of the process, names as written, sorted.
    environment: Vec<(String, String)>,
}

/// Proxy addresses for plain and secure sites; `None` connects directly.
#[derive(Debug, PartialEq, Eq)]
struct ProtocolProxies {
    http: Option<String>,
    https: Option<String>,
}

impl ProxySnapshot {
    fn read() -> Self {
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut snapshot = Self {
            environment: proxy_variables(std::env::vars_os()),
            ..Self::default()
        };
        #[cfg(windows)]
        snapshot.read_registry();
        snapshot
    }

    /// The same values reqwest reads when it builds a client.
    #[cfg(windows)]
    fn read_registry(&mut self) {
        let Ok(settings) = windows_registry::CURRENT_USER
            .open(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        else {
            return;
        };
        self.enabled = settings
            .get_u32("ProxyEnable")
            .is_ok_and(|value| value != 0);
        self.server = settings.get_string("ProxyServer").ok();
        self.overrides = settings.get_string("ProxyOverride").ok();
        self.auto_config_url = settings.get_string("AutoConfigURL").ok();
    }

    /// A builder that routes requests the way Windows would for this snapshot.
    fn builder(&self) -> ClientBuilder {
        let Some(proxies) = self.per_protocol() else {
            // reqwest reads the same settings itself when the client is built.
            return Client::builder();
        };
        let bypass = NoProxy::from_string(&self.bypass_list());
        let mut builder = Client::builder().no_proxy();
        let proxies = [
            proxies.http.as_deref().map(Proxy::http),
            proxies.https.as_deref().map(Proxy::https),
        ];
        for proxy in proxies.into_iter().flatten() {
            match proxy {
                Ok(proxy) => builder = builder.proxy(proxy.no_proxy(bypass.clone())),
                Err(error) => tracing::warn!(%error, "system proxy address is invalid; ignored"),
            }
        }
        builder
    }

    /// Proxies listed per protocol, `http=…;https=…;socks=…`. reqwest takes the whole list
    /// for one address, so the launcher would bypass the VPN or lose the network.
    fn per_protocol(&self) -> Option<ProtocolProxies> {
        let server = self
            .server
            .as_deref()
            .filter(|server| self.enabled && server.contains('='))?;
        // Proxy variables win over the registry, and reqwest reads those correctly.
        if self
            .environment
            .iter()
            .any(|(name, value)| !value.is_empty() && !name.eq_ignore_ascii_case("NO_PROXY"))
        {
            return None;
        }
        let (mut http, mut https, mut socks) = (None, None, None);
        for entry in server.split(';') {
            let Some((protocol, address)) = entry.split_once('=') else {
                continue;
            };
            let address = address.trim();
            // Windows speaks plain HTTP to the proxy for secure sites too, through CONNECT.
            // SOCKS resolves names on the proxy side: the VPN knows the hosts blocked locally.
            let (slot, scheme) = match protocol.trim().to_ascii_lowercase().as_str() {
                "http" => (&mut http, "http"),
                "https" => (&mut https, "http"),
                "socks" => (&mut socks, "socks5h"),
                _ => continue,
            };
            if !address.is_empty() {
                *slot = Some(if address.contains("://") {
                    address.to_owned()
                } else {
                    format!("{scheme}://{address}")
                });
            }
        }
        // A protocol without its own proxy goes through SOCKS, if any, like in Windows.
        Some(ProtocolProxies {
            http: http.or_else(|| socks.clone()),
            https: https.or(socks),
        })
    }

    /// Hosts that skip the proxy, converted the way reqwest converts `ProxyOverride`.
    fn bypass_list(&self) -> String {
        if let Some((_, value)) = self
            .environment
            .iter()
            .find(|(name, value)| name.eq_ignore_ascii_case("NO_PROXY") && !value.is_empty())
        {
            return value.clone();
        }
        self.overrides
            .as_deref()
            .map(|list| {
                list.split(';')
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join(",")
                    .replace("*.", "")
            })
            .unwrap_or_default()
    }

    /// The PAC script address when it is the only proxy setting.
    fn pac_only(&self) -> Option<&str> {
        let manual = self.enabled
            && self
                .server
                .as_deref()
                .is_some_and(|server| !server.is_empty());
        self.auto_config_url
            .as_deref()
            .filter(|url| !url.trim().is_empty() && !manual)
    }
}

/// The proxy variables among `variables`, in any letter case, in a stable order.
fn proxy_variables(variables: impl Iterator<Item = (OsString, OsString)>) -> Vec<(String, String)> {
    let mut found: Vec<_> = variables
        .filter_map(|(name, value)| {
            let name = name.into_string().ok()?;
            PROXY_VARIABLES
                .iter()
                .any(|known| name.eq_ignore_ascii_case(known))
                .then(|| (name, value.to_string_lossy().into_owned()))
        })
        .collect();
    found.sort();
    found
}

/// PAC scripts are not evaluated; say so once per address, since every client sees it.
fn warn_about_pac(snapshot: &ProxySnapshot) {
    static WARNED: Mutex<Option<String>> = Mutex::new(None);
    let Some(url) = snapshot.pac_only() else {
        return;
    };
    let mut warned = WARNED.lock().unwrap_or_else(PoisonError::into_inner);
    if warned.as_deref() != Some(url) {
        tracing::warn!(
            url,
            "system proxy is a PAC script, which is not supported; connecting directly"
        );
        *warned = Some(url.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::atomic::{AtomicUsize, Ordering},
        thread,
    };

    use super::*;

    const ANSWER: &[u8] = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok";

    fn system_proxy(server: &str) -> ProxySnapshot {
        ProxySnapshot {
            enabled: true,
            server: Some(server.into()),
            ..ProxySnapshot::default()
        }
    }

    /// A client whose snapshot comes from `current`; counts builds and snapshot reads.
    fn counted(
        current: &Arc<Mutex<ProxySnapshot>>,
        interval: Duration,
    ) -> (SharedClient, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let builds = Arc::new(AtomicUsize::new(0));
        let reads = Arc::new(AtomicUsize::new(0));
        let (build_counter, read_counter, current) =
            (builds.clone(), reads.clone(), current.clone());
        let shared = SharedClient::with_source(
            move |builder| {
                build_counter.fetch_add(1, Ordering::SeqCst);
                builder.no_proxy()
            },
            move || {
                read_counter.fetch_add(1, Ordering::SeqCst);
                current.lock().unwrap().clone()
            },
            interval,
        )
        .unwrap();
        (shared, builds, reads)
    }

    #[test]
    fn client_is_rebuilt_only_when_the_proxy_changes() {
        let current = Arc::new(Mutex::new(ProxySnapshot::default()));
        let (shared, builds, _) = counted(&current, Duration::ZERO);
        assert_eq!(builds.load(Ordering::SeqCst), 1);
        shared.current();
        shared.current();
        assert_eq!(builds.load(Ordering::SeqCst), 1);

        // The VPN app turns the system proxy on.
        *current.lock().unwrap() = system_proxy("127.0.0.1:10809");
        shared.current();
        assert_eq!(builds.load(Ordering::SeqCst), 2);
        // Clones share the rebuilt client.
        shared.clone().current();
        assert_eq!(builds.load(Ordering::SeqCst), 2);

        current.lock().unwrap().environment = vec![("https_proxy".into(), "http://p:1".into())];
        shared.current();
        assert_eq!(builds.load(Ordering::SeqCst), 3);

        // And off again.
        *current.lock().unwrap() = ProxySnapshot::default();
        shared.current();
        assert_eq!(builds.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn settings_are_read_at_most_once_per_interval() {
        let current = Arc::new(Mutex::new(ProxySnapshot::default()));
        let (shared, builds, reads) = counted(&current, Duration::from_secs(3600));
        *current.lock().unwrap() = system_proxy("127.0.0.1:10809");
        for _ in 0..10 {
            shared.current();
        }
        assert_eq!(reads.load(Ordering::SeqCst), 1);
        assert_eq!(builds.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn proxy_variables_are_found_in_any_case() {
        let variables = [
            ("Path", "C:\\Windows"),
            ("https_proxy", "http://127.0.0.1:10809"),
            ("No_Proxy", "localhost"),
            ("HTTP_PROXY_EXTRA", "x"),
            ("ALL_PROXY", "socks5://127.0.0.1:10808"),
        ]
        .map(|(name, value)| (OsString::from(name), OsString::from(value)));
        assert_eq!(
            proxy_variables(variables.into_iter()),
            [
                ("ALL_PROXY", "socks5://127.0.0.1:10808"),
                ("No_Proxy", "localhost"),
                ("https_proxy", "http://127.0.0.1:10809"),
            ]
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
        );
    }

    #[test]
    fn proxies_listed_per_protocol_are_split() {
        let proxies = |server: &str| system_proxy(server).per_protocol();
        assert_eq!(
            proxies(
                "http=127.0.0.1:10809;https=127.0.0.1:10810;ftp=127.0.0.1:1;socks=127.0.0.1:10808"
            ),
            Some(ProtocolProxies {
                http: Some("http://127.0.0.1:10809".into()),
                https: Some("http://127.0.0.1:10810".into()),
            })
        );
        // v2rayN's SOCKS-only template: names are resolved by the proxy.
        assert_eq!(
            proxies("socks=127.0.0.1:10808"),
            Some(ProtocolProxies {
                http: Some("socks5h://127.0.0.1:10808".into()),
                https: Some("socks5h://127.0.0.1:10808".into()),
            })
        );
        assert_eq!(
            proxies("HTTP=http://127.0.0.1:10809"),
            Some(ProtocolProxies {
                http: Some("http://127.0.0.1:10809".into()),
                https: None,
            })
        );
        // One address for everything is left to reqwest, which reads it correctly.
        assert_eq!(proxies("127.0.0.1:10809"), None);

        let mut disabled = system_proxy("socks=127.0.0.1:10808");
        disabled.enabled = false;
        assert_eq!(disabled.per_protocol(), None);
        let mut environment = system_proxy("socks=127.0.0.1:10808");
        environment.environment = vec![("HTTPS_PROXY".into(), "http://127.0.0.1:3128".into())];
        assert_eq!(environment.per_protocol(), None);
    }

    #[test]
    fn bypass_list_follows_reqwest_conversion() {
        let mut snapshot = system_proxy("socks=127.0.0.1:10808");
        snapshot.overrides = Some("localhost; *.local;<local>".into());
        assert_eq!(snapshot.bypass_list(), "localhost,local,<local>");
        snapshot.environment = vec![("no_proxy".into(), "example.com".into())];
        assert_eq!(snapshot.bypass_list(), "example.com");
    }

    #[test]
    fn pac_is_reported_only_without_a_manual_proxy() {
        let mut snapshot = ProxySnapshot {
            auto_config_url: Some("http://127.0.0.1:10809/pac".into()),
            ..ProxySnapshot::default()
        };
        assert_eq!(snapshot.pac_only(), Some("http://127.0.0.1:10809/pac"));
        snapshot.server = Some("127.0.0.1:10809".into());
        assert_eq!(snapshot.pac_only(), Some("http://127.0.0.1:10809/pac"));
        snapshot.enabled = true;
        assert_eq!(snapshot.pac_only(), None);
    }

    /// Sends one request with a client built for `snapshot`; the answer must arrive.
    async fn fetch(snapshot: ProxySnapshot, url: &str) {
        let shared = SharedClient::with_source(
            |builder| builder,
            move || snapshot.clone(),
            Duration::from_secs(3600),
        )
        .unwrap();
        let response = shared.current().get(url).send().await.unwrap();
        assert_eq!(response.text().await.unwrap(), "ok");
    }

    #[tokio::test]
    async fn requests_go_through_the_proxy_listed_per_protocol() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let proxy = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0_u8; 1024];
            let read = stream.read(&mut buffer).unwrap();
            stream.write_all(ANSWER).unwrap();
            String::from_utf8_lossy(&buffer[..read]).into_owned()
        });
        fetch(
            system_proxy(&format!("http=127.0.0.1:{port};socks=127.0.0.1:1")),
            "http://chelauncher.invalid/probe",
        )
        .await;
        assert!(
            proxy
                .join()
                .unwrap()
                .starts_with("GET http://chelauncher.invalid/probe HTTP/1.1")
        );
    }

    #[tokio::test]
    async fn socks_only_proxy_resolves_names_itself() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let proxy = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut greeting = [0_u8; 3];
            stream.read_exact(&mut greeting).unwrap();
            stream.write_all(&[5, 0]).unwrap();
            let mut head = [0_u8; 5];
            stream.read_exact(&mut head).unwrap();
            let mut destination = vec![0_u8; usize::from(head[4]) + 2];
            stream.read_exact(&mut destination).unwrap();
            stream
                .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 80])
                .unwrap();
            let mut buffer = [0_u8; 1024];
            let read = stream.read(&mut buffer).unwrap();
            stream.write_all(ANSWER).unwrap();
            let request = String::from_utf8_lossy(&buffer[..read]).into_owned();
            (greeting, head, destination, request)
        });
        fetch(
            system_proxy(&format!("socks=127.0.0.1:{port}")),
            "http://chelauncher.invalid/probe",
        )
        .await;
        let (greeting, head, destination, request) = proxy.join().unwrap();
        // SOCKS5 without a password, then a connection by name, not by a local DNS answer.
        assert_eq!(greeting, [5, 1, 0]);
        assert_eq!(head, [5, 1, 0, 3, 19]);
        assert_eq!(destination, b"chelauncher.invalid\x00\x50");
        assert!(request.starts_with("GET /probe HTTP/1.1"));
    }
}
