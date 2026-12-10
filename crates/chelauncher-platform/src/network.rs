use std::time::Duration;

use chelauncher_domain::Result;
use tokio::task::JoinSet;

use crate::proxy::SharedClient;

/// Services the launcher downloads from; one answering is enough to count as online.
const PROBES: [&str; 3] = [
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
    "https://api.modrinth.com/",
    "https://meta.fabricmc.net/",
];

/// Tells whether the internet is reachable, through the same system proxy as downloads.
#[derive(Debug, Clone)]
pub struct ConnectionProbe {
    client: SharedClient,
}

impl ConnectionProbe {
    pub fn new() -> Result<Self> {
        let client = SharedClient::new(|builder| {
            builder
                .connect_timeout(Duration::from_secs(4))
                .timeout(Duration::from_secs(6))
                .user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")))
        })?;
        Ok(Self { client })
    }

    /// Any HTTP answer, even an error status, proves the network works.
    pub async fn online(&self) -> bool {
        let mut probes = JoinSet::new();
        let client = self.client.current();
        for url in PROBES {
            probes.spawn(client.head(url).send());
        }
        while let Some(result) = probes.join_next().await {
            if matches!(result, Ok(Ok(_))) {
                return true;
            }
        }
        false
    }
}
