//! A fresh certificate per room. The invitation pins its SHA-256 digest.
//! The public certificate is sent first so it needn't be pasted into chat.
//! After checking the pin, rustls verifies the certificate and the handshake
//! normally, with that certificate as the only trust anchor for this socket.
use crate::{Result, problem};
use sha2::{Digest, Sha256};
use std::net::SocketAddrV4;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream};
use tokio_rustls::{
    TlsAcceptor, TlsConnector,
    rustls::{
        ClientConfig, RootCertStore, ServerConfig,
        crypto::aws_lc_rs,
        pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName},
        version::TLS13,
    },
};

const NAME: &str = "together.invalid";
pub(super) type Pin = [u8; 32];

pub(super) struct Identity {
    cert: CertificateDer<'static>,
    acceptor: TlsAcceptor,
}

impl Identity {
    pub fn new() -> Result<Self> {
        let trouble = || problem("Не удалось подготовить защищённую комнату.");
        let rcgen::CertifiedKey { cert, signing_key } =
            rcgen::generate_simple_self_signed(vec![NAME.to_owned()]).map_err(|_| trouble())?;
        let key = PrivatePkcs8KeyDer::from(signing_key.serialize_der());
        let cert = cert.der().clone();
        let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_protocol_versions(&[&TLS13])
            .map_err(|_| trouble())?
            .with_no_client_auth()
            .with_single_cert(vec![cert.clone()], key.into())
            .map_err(|_| trouble())?;
        Ok(Self {
            cert,
            acceptor: TlsAcceptor::from(Arc::new(config)),
        })
    }

    pub fn pin(&self) -> Pin {
        Sha256::digest(self.cert.as_ref()).into()
    }

    pub async fn accept(
        &self,
        mut stream: TcpStream,
    ) -> std::io::Result<tokio_rustls::server::TlsStream<TcpStream>> {
        stream.set_nodelay(true)?;
        let len = u16::try_from(self.cert.len()).map_err(std::io::Error::other)?;
        stream.write_u16(len).await?;
        stream.write_all(self.cert.as_ref()).await?;
        self.acceptor.accept(stream).await
    }
}

#[derive(Clone)]
pub(super) struct Peer {
    pub endpoint: SocketAddrV4,
    pub source: std::net::Ipv4Addr,
    pub pin: Pin,
}

impl Peer {
    pub async fn connect(&self) -> Result<tokio_rustls::client::TlsStream<TcpStream>> {
        let unreachable = || {
            problem("Комната недоступна. Проверьте, что она открыта и вы в одной домашней сети.")
        };
        let unknown =
            || problem("Не удалось подтвердить комнату. Запросите у хозяина новое приглашение.");
        let socket = TcpSocket::new_v4().map_err(|_| unreachable())?;
        socket
            .bind(SocketAddrV4::new(self.source, 0).into())
            .map_err(|_| unreachable())?;
        let mut stream = socket
            .connect(self.endpoint.into())
            .await
            .map_err(|_| unreachable())?;
        stream.set_nodelay(true).map_err(|_| unreachable())?;
        let len = usize::from(stream.read_u16().await.map_err(|_| unreachable())?);
        if !(128..=2048).contains(&len) {
            return Err(unknown());
        }
        let mut bytes = vec![0u8; len];
        stream
            .read_exact(&mut bytes)
            .await
            .map_err(|_| unreachable())?;
        if Pin::from(Sha256::digest(&bytes)) != self.pin {
            return Err(unknown());
        }
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from(bytes))
            .map_err(|_| unknown())?;
        let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_protocol_versions(&[&TLS13])
            .map_err(|_| unknown())?
            .with_root_certificates(roots)
            .with_no_client_auth();
        TlsConnector::from(Arc::new(config))
            .connect(ServerName::try_from(NAME).map_err(|_| unknown())?, stream)
            .await
            .map_err(|_| unknown())
    }
}
