//! A local Yggdrasil API for vanilla: authlib-injector sends the game's skin lookups here,
//! because vanilla loads no mods and only asks the official skin service.

use std::{
    net::Ipv4Addr,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use chelauncher_domain::{
    DomainError, Result,
    profile::{offline_player_uuid, validate_nickname},
};
use rsa::{
    RsaPrivateKey,
    pkcs1v15::SigningKey,
    pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey, LineEnding},
    signature::{SignatureEncoding, Signer},
};
use serde_json::{Value, json};
use sha1::Sha1;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};
use uuid::Uuid;

const KEY_BITS: usize = 2048;
const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 64 * 1024;
const PROFILE_PATH: &str = "/sessionserver/session/minecraft/profile/";

/// Signs texture properties: authlib-injector swaps Mojang's key in the game for this one.
#[derive(Debug)]
pub struct SkinKey {
    signing: SigningKey<Sha1>,
    public_pem: String,
}

impl SkinKey {
    /// Loads the launcher's key, creating it on first use.
    pub async fn load_or_create(file: &Path) -> Result<Self> {
        let key = match tokio::fs::read_to_string(file).await {
            Ok(pem) => RsaPrivateKey::from_pkcs8_pem(&pem).map_err(internal)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let key = tokio::task::spawn_blocking(|| {
                    RsaPrivateKey::new(&mut rsa::rand_core::OsRng, KEY_BITS)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                let pem = key.to_pkcs8_pem(LineEnding::LF).map_err(internal)?;
                if let Some(parent) = file.parent() {
                    tokio::fs::create_dir_all(parent).await.map_err(io_error)?;
                }
                tokio::fs::write(file, pem.as_bytes())
                    .await
                    .map_err(io_error)?;
                key
            }
            Err(error) => return Err(io_error(error)),
        };
        Self::new(key)
    }

    fn new(key: RsaPrivateKey) -> Result<Self> {
        let public_pem = key
            .to_public_key()
            .to_public_key_pem(LineEnding::LF)
            .map_err(internal)?;
        Ok(Self {
            signing: SigningKey::new(key),
            public_pem,
        })
    }

    fn sign(&self, value: &str) -> String {
        BASE64.encode(self.signing.sign(value.as_bytes()).to_bytes())
    }
}

/// The player whose skin the game shows.
#[derive(Debug)]
pub struct Player {
    pub name: String,
    pub id: Uuid,
    pub skin: Vec<u8>,
    pub slim: bool,
    /// Names the texture; the game caches skins by it, so it changes with the skin.
    pub skin_id: Uuid,
}

/// Serves until dropped; the game reads skins from it while it runs.
#[derive(Debug)]
pub struct SkinServer {
    api: Arc<Api>,
    task: JoinHandle<()>,
}

impl Drop for SkinServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl SkinServer {
    pub async fn start(key: Arc<SkinKey>, player: Player) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(io_error)?;
        let port = listener.local_addr().map_err(io_error)?.port();
        let api = Arc::new(Api::new(key, player, format!("http://127.0.0.1:{port}")));
        let task = tokio::spawn(serve(listener, api.clone()));
        Ok(Self { api, task })
    }

    /// Arguments that put authlib-injector between the game and this server.
    pub fn jvm_args(&self, agent: &Path) -> Vec<String> {
        vec![
            format!("-javaagent:{}={}/", agent.display(), self.api.root),
            // The agent takes the metadata from here instead of asking for it at startup.
            format!(
                "-Dauthlibinjector.yggdrasil.prefetched={}",
                BASE64.encode(self.api.metadata.to_string())
            ),
            "-Dauthlibinjector.noShowServerName".into(),
        ]
    }
}

async fn serve(listener: TcpListener, api: Arc<Api>) {
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            continue;
        };
        let api = api.clone();
        tokio::spawn(async move {
            // A silent or broken client only loses its own connection.
            let _ = tokio::time::timeout(Duration::from_secs(10), answer(stream, &api)).await;
        });
    }
}

/// One request per connection: the agent and the game open a new one for every lookup.
async fn answer(mut stream: TcpStream, api: &Api) -> std::io::Result<()> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0; 4096];
    let head_end = loop {
        if let Some(end) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break end + 4;
        }
        if buffer.len() > MAX_HEAD {
            return Ok(());
        }
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..read]);
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut request = lines.next().unwrap_or_default().split(' ');
    let (method, target) = (
        request.next().unwrap_or_default(),
        request.next().unwrap_or_default(),
    );
    let length = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    if length > MAX_BODY {
        return Ok(());
    }
    let mut body = buffer.split_off(head_end);
    while body.len() < length {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Ok(());
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(length);
    stream
        .write_all(&api.respond(method, target, &body).to_bytes())
        .await?;
    stream.shutdown().await
}

#[derive(Debug, PartialEq, Eq)]
struct Reply {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

impl Reply {
    fn json(value: &Value) -> Self {
        Self {
            status: 200,
            content_type: "application/json; charset=utf-8",
            body: value.to_string().into_bytes(),
        }
    }

    fn empty() -> Self {
        Self {
            status: 204,
            content_type: "",
            body: Vec::new(),
        }
    }

    fn not_found() -> Self {
        Self::json(&json!({ "error": "NotFoundException", "errorMessage": "Not Found" }))
            .with_status(404)
    }

    fn with_status(mut self, status: u16) -> Self {
        self.status = status;
        self
    }

    fn to_bytes(&self) -> Vec<u8> {
        let reason = match self.status {
            200 => "OK",
            204 => "No Content",
            _ => "Not Found",
        };
        // A 204 carries neither a body nor its length.
        let length = if self.status == 204 {
            String::new()
        } else {
            format!(
                "Content-Type: {}\r\nContent-Length: {}\r\n",
                self.content_type,
                self.body.len()
            )
        };
        let head = format!(
            "HTTP/1.1 {} {reason}\r\nConnection: close\r\n{length}\r\n",
            self.status
        );
        let mut bytes = head.into_bytes();
        bytes.extend_from_slice(&self.body);
        bytes
    }
}

#[derive(Debug)]
struct Api {
    key: Arc<SkinKey>,
    player: Player,
    root: String,
    metadata: Value,
}

impl Api {
    fn new(key: Arc<SkinKey>, player: Player, root: String) -> Self {
        let metadata = json!({
            "meta": {
                "serverName": "Chelauncher",
                "implementationName": "Chelauncher",
                "implementationVersion": env!("CARGO_PKG_VERSION"),
                "feature.non_email_login": true,
            },
            // The game only downloads skins from these hosts.
            "skinDomains": ["127.0.0.1"],
            "signaturePublickey": key.public_pem,
        });
        Self {
            key,
            player,
            root,
            metadata,
        }
    }

    fn texture_path(&self) -> String {
        format!("/textures/{}", self.player.skin_id.simple())
    }

    fn respond(&self, method: &str, target: &str, body: &[u8]) -> Reply {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let parameter = |name: &str| {
            query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value)
        };
        match (method, path) {
            ("GET", "/") => Reply::json(&self.metadata),
            ("GET", "/sessionserver/session/minecraft/hasJoined") => {
                // The host of a LAN world checks joining players here. Offline accounts cannot
                // prove who they are, so every valid nickname gets its offline identity.
                match parameter("username").filter(|name| validate_nickname(name).is_ok()) {
                    Some(name) => Reply::json(&self.profile(name, offline_player_uuid(name), true)),
                    None => Reply::empty(),
                }
            }
            ("POST", "/sessionserver/session/minecraft/join") => Reply::empty(),
            ("POST", "/api/profiles/minecraft") => {
                let names = serde_json::from_slice::<Vec<String>>(body).unwrap_or_default();
                let found = names
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&self.player.name));
                Reply::json(&if found {
                    json!([{ "id": self.player.id.simple().to_string(), "name": self.player.name }])
                } else {
                    json!([])
                })
            }
            ("GET", path) if path == self.texture_path() => Reply {
                status: 200,
                content_type: "image/png",
                body: self.player.skin.clone(),
            },
            ("GET", path) if path.starts_with(PROFILE_PATH) => {
                match Uuid::try_parse(&path[PROFILE_PATH.len()..]) {
                    Ok(id) if id == self.player.id => Reply::json(&self.profile(
                        &self.player.name,
                        id,
                        parameter("unsigned") == Some("false"),
                    )),
                    _ => Reply::empty(),
                }
            }
            _ => Reply::not_found(),
        }
    }

    /// A game profile; only the launcher's player carries a skin.
    fn profile(&self, name: &str, id: Uuid, signed: bool) -> Value {
        let mut properties = Vec::new();
        if id == self.player.id {
            let mut skin = json!({ "url": format!("{}{}", self.root, self.texture_path()) });
            if self.player.slim {
                skin["metadata"] = json!({ "model": "slim" });
            }
            let textures = json!({
                "timestamp": SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |time| time.as_millis()),
                "profileId": id.simple().to_string(),
                "profileName": name,
                "textures": { "SKIN": skin },
            });
            let value = BASE64.encode(textures.to_string());
            let mut property = json!({ "name": "textures", "value": value });
            if signed {
                property["signature"] = json!(self.key.sign(&value));
            }
            properties.push(property);
        }
        json!({ "id": id.simple().to_string(), "name": name, "properties": properties })
    }
}

#[allow(clippy::needless_pass_by_value)] // Shaped for `map_err`.
fn internal(error: impl ToString) -> DomainError {
    DomainError::Internal(error.to_string())
}

#[allow(clippy::needless_pass_by_value)] // Shaped for `map_err`.
fn io_error(error: std::io::Error) -> DomainError {
    DomainError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use rsa::{
        RsaPublicKey,
        pkcs1v15::{Signature, VerifyingKey},
        pkcs8::DecodePublicKey,
        signature::Verifier,
    };

    use super::*;

    fn api(slim: bool) -> Api {
        let key = RsaPrivateKey::new(&mut rsa::rand_core::OsRng, 1024).unwrap();
        Api::new(
            Arc::new(SkinKey::new(key).unwrap()),
            Player {
                name: "Chebupelka".into(),
                id: offline_player_uuid("Chebupelka"),
                skin: b"\x89PNG skin".to_vec(),
                slim,
                skin_id: Uuid::nil(),
            },
            "http://127.0.0.1:25585".into(),
        )
    }

    fn json_body(reply: &Reply) -> Value {
        assert_eq!(reply.status, 200);
        serde_json::from_slice(&reply.body).unwrap()
    }

    #[test]
    fn signed_profile_carries_a_verifiable_skin() {
        let api = api(true);
        let id = api.player.id.simple();
        let profile =
            json_body(&api.respond("GET", &format!("{PROFILE_PATH}{id}?unsigned=false"), b""));
        assert_eq!(profile["name"], "Chebupelka");
        let property = &profile["properties"][0];
        let value = property["value"].as_str().unwrap();
        let signature = BASE64
            .decode(property["signature"].as_str().unwrap())
            .unwrap();
        // The game checks the signature with the key from the metadata.
        let metadata = json_body(&api.respond("GET", "/", b""));
        let public =
            RsaPublicKey::from_public_key_pem(metadata["signaturePublickey"].as_str().unwrap())
                .unwrap();
        VerifyingKey::<Sha1>::new(public)
            .verify(
                value.as_bytes(),
                &Signature::try_from(signature.as_slice()).unwrap(),
            )
            .unwrap();

        let textures: Value = serde_json::from_slice(&BASE64.decode(value).unwrap()).unwrap();
        let skin = &textures["textures"]["SKIN"];
        assert_eq!(skin["metadata"]["model"], "slim");
        let url = skin["url"].as_str().unwrap();
        assert!(url.starts_with("http://127.0.0.1:25585/textures/"));
        let png = api.respond("GET", url.trim_start_matches(&api.root), b"");
        assert_eq!(
            (png.content_type, png.body.as_slice()),
            ("image/png", &b"\x89PNG skin"[..])
        );
    }

    #[test]
    fn answers_lookups_the_way_the_game_expects() {
        let api = api(false);
        let unsigned = json_body(&api.respond(
            "GET",
            &format!("{PROFILE_PATH}{}", api.player.id.simple()),
            b"",
        ));
        assert!(unsigned["properties"][0].get("signature").is_none());
        let classic: Value = serde_json::from_slice(
            &BASE64
                .decode(unsigned["properties"][0]["value"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        assert!(classic["textures"]["SKIN"].get("metadata").is_none());

        let stranger = offline_player_uuid("Stranger").simple();
        assert_eq!(
            api.respond("GET", &format!("{PROFILE_PATH}{stranger}"), b""),
            Reply::empty()
        );
        assert_eq!(
            json_body(&api.respond(
                "POST",
                "/api/profiles/minecraft",
                br#"["chebupelka","Stranger"]"#
            )),
            json!([{ "id": api.player.id.simple().to_string(), "name": "Chebupelka" }])
        );
        let joined = json_body(&api.respond(
            "GET",
            "/sessionserver/session/minecraft/hasJoined?username=Stranger&serverId=abc",
            b"",
        ));
        assert_eq!(joined["id"], stranger.to_string());
        assert_eq!(joined["properties"], json!([]));
        assert_eq!(
            api.respond(
                "GET",
                "/sessionserver/session/minecraft/hasJoined?username=bad%20name",
                b""
            ),
            Reply::empty()
        );
        assert_eq!(api.respond("GET", "/textures/other", b"").status, 404);
    }

    #[tokio::test]
    async fn serves_over_http() {
        let key = Arc::new(
            SkinKey::new(RsaPrivateKey::new(&mut rsa::rand_core::OsRng, 1024).unwrap()).unwrap(),
        );
        let server = SkinServer::start(
            key,
            Player {
                name: "Chebupelka".into(),
                id: offline_player_uuid("Chebupelka"),
                skin: b"png".to_vec(),
                slim: false,
                skin_id: Uuid::nil(),
            },
        )
        .await
        .unwrap();
        let address = server.api.root.trim_start_matches("http://").to_owned();
        let body = br#"["Chebupelka"]"#;
        let mut stream = TcpStream::connect(address).await.unwrap();
        stream
            .write_all(
                format!(
                    "POST /api/profiles/minecraft HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        stream.write_all(body).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        assert!(response.ends_with(r#""name":"Chebupelka"}]"#), "{response}");

        let agent_args = server.jvm_args(Path::new("agent.jar"));
        assert_eq!(
            agent_args[0],
            format!("-javaagent:agent.jar={}/", server.api.root)
        );
    }
}
