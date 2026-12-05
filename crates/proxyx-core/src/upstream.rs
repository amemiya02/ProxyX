//! Upstream connector: DNS, TCP and TLS with per-phase timing, feeding a
//! pooled hyper client that speaks HTTP/1.1 and HTTP/2.

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use http::Uri;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::{Connected, Connection};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use rustls::ClientConfig;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::capture::BoxError;
use crate::model::TlsInfo;

pub type ProxyBody = http_body_util::combinators::BoxBody<bytes::Bytes, BoxError>;
pub type HttpClient = Client<Connector, ProxyBody>;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Facts about one upstream connection, attached to every response that
/// travels over it.
#[derive(Clone, Debug)]
pub struct ConnInfo {
    pub remote: SocketAddr,
    pub dns_ms: f64,
    pub connect_ms: f64,
    pub tls_ms: Option<f64>,
    pub tls: Option<TlsInfo>,
    /// Set once the setup cost has been attributed to a request.
    pub reported: Arc<AtomicBool>,
}

pub enum Stream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Stream::Tls(s) => Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Stream::Tls(s) => Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_write_vectored(cx, bufs),
            Stream::Tls(s) => Pin::new(s).poll_write_vectored(cx, bufs),
        }
    }

    fn is_write_vectored(&self) -> bool {
        match self {
            Stream::Plain(s) => s.is_write_vectored(),
            Stream::Tls(s) => s.is_write_vectored(),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_flush(cx),
            Stream::Tls(s) => Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Stream::Tls(s) => Pin::new(s).poll_shutdown(cx),
        }
    }
}

pub struct Conn {
    io: TokioIo<Stream>,
    info: ConnInfo,
    h2: bool,
}

impl Connection for Conn {
    fn connected(&self) -> Connected {
        let c = Connected::new().extra(self.info.clone());
        if self.h2 { c.negotiated_h2() } else { c }
    }
}

impl hyper::rt::Read for Conn {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: hyper::rt::ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().io).poll_read(cx, buf)
    }
}

impl hyper::rt::Write for Conn {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().io).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().io).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().io).poll_shutdown(cx)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().io).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }
}

/// Upstream TLS configurations: verified against the platform trust store, or
/// not verified at all when the user opts in.
pub struct TlsConfigs {
    verified: Arc<ClientConfig>,
    insecure: Arc<ClientConfig>,
}

impl TlsConfigs {
    fn new(alpn: &[&[u8]]) -> Result<Self, crate::Error> {
        use rustls_platform_verifier::BuilderVerifierExt;
        let provider = crate::util::crypto_provider();
        let mut verified = ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .map_err(|e| crate::Error::Tls(e.to_string()))?
            .with_platform_verifier()
            .map_err(|e| crate::Error::Tls(e.to_string()))?
            .with_no_client_auth();
        let mut insecure = ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .map_err(|e| crate::Error::Tls(e.to_string()))?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoVerify(provider)))
            .with_no_client_auth();
        for cfg in [&mut verified, &mut insecure] {
            cfg.alpn_protocols = alpn.iter().map(|p| p.to_vec()).collect();
        }
        Ok(Self {
            verified: Arc::new(verified),
            insecure: Arc::new(insecure),
        })
    }
}

#[derive(Debug)]
struct NoVerify(Arc<rustls::crypto::CryptoProvider>);

impl rustls::client::danger::ServerCertVerifier for NoVerify {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[derive(Clone)]
pub struct Connector {
    tls: Arc<TlsConfigs>,
    insecure: Arc<AtomicBool>,
    opened: Arc<AtomicU64>,
}

impl Connector {
    pub fn opened(&self) -> u64 {
        self.opened.load(Ordering::Relaxed)
    }
}

impl tower_service::Service<Uri> for Connector {
    type Response = Conn;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<Conn, BoxError>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), BoxError>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, uri: Uri) -> Self::Future {
        let this = self.clone();
        Box::pin(async move {
            let https = uri.scheme_str() == Some("https");
            let host = uri.host().ok_or("request URL has no host")?;
            let host = host.trim_start_matches('[').trim_end_matches(']').to_owned();
            let port = uri.port_u16().unwrap_or(if https { 443 } else { 80 });

            let t0 = Instant::now();
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
                .await
                .map_err(|e| format!("DNS lookup for {host} failed: {e}"))?
                .collect();
            let dns_ms = ms(t0);
            if addrs.is_empty() {
                return Err(format!("DNS lookup for {host} returned no addresses").into());
            }

            let t1 = Instant::now();
            let (tcp, remote) = connect_any(&addrs)
                .await
                .map_err(|e| format!("could not connect to {host}:{port}: {e}"))?;
            let _ = tcp.set_nodelay(true);
            let connect_ms = ms(t1);
            this.opened.fetch_add(1, Ordering::Relaxed);

            let mut info = ConnInfo {
                remote,
                dns_ms,
                connect_ms,
                tls_ms: None,
                tls: None,
                reported: Arc::new(AtomicBool::new(false)),
            };

            if !https {
                return Ok(Conn {
                    io: TokioIo::new(Stream::Plain(tcp)),
                    info,
                    h2: false,
                });
            }

            let cfg = if this.insecure.load(Ordering::Relaxed) {
                this.tls.insecure.clone()
            } else {
                this.tls.verified.clone()
            };
            let name = ServerName::try_from(host.clone())
                .map_err(|_| format!("invalid TLS server name: {host}"))?;
            let t2 = Instant::now();
            let stream = tokio::time::timeout(CONNECT_TIMEOUT, TlsConnector::from(cfg).connect(name, tcp))
                .await
                .map_err(|_| format!("TLS handshake with {host} timed out"))?
                .map_err(|e| format!("TLS handshake with {host} failed: {e}"))?;
            info.tls_ms = Some(ms(t2));

            let (_, session) = stream.get_ref();
            let alpn = session.alpn_protocol().map(|p| String::from_utf8_lossy(p).into_owned());
            let h2 = alpn.as_deref() == Some("h2");
            info.tls = Some(TlsInfo {
                version: session
                    .protocol_version()
                    .map(tls_version_name)
                    .unwrap_or_default(),
                cipher: session
                    .negotiated_cipher_suite()
                    .map(|s| format!("{:?}", s.suite()))
                    .unwrap_or_default(),
                alpn: alpn.unwrap_or_default(),
            });

            Ok(Conn {
                io: TokioIo::new(Stream::Tls(Box::new(stream))),
                info,
                h2,
            })
        })
    }
}

fn tls_version_name(v: rustls::ProtocolVersion) -> String {
    match v {
        rustls::ProtocolVersion::TLSv1_2 => "TLS 1.2".into(),
        rustls::ProtocolVersion::TLSv1_3 => "TLS 1.3".into(),
        other => format!("{other:?}"),
    }
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

/// Try each address in turn, giving later ones a chance when an early one
/// (often an unreachable IPv6 route) stalls.
pub async fn connect_any(addrs: &[SocketAddr]) -> io::Result<(TcpStream, SocketAddr)> {
    let per_attempt = if addrs.len() > 1 {
        Duration::from_secs(5)
    } else {
        CONNECT_TIMEOUT
    };
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no addresses");
    for addr in addrs {
        match tokio::time::timeout(per_attempt, TcpStream::connect(addr)).await {
            Ok(Ok(s)) => return Ok((s, *addr)),
            Ok(Err(e)) => last = e,
            Err(_) => last = io::Error::new(io::ErrorKind::TimedOut, "connection timed out"),
        }
    }
    Err(last)
}

pub struct Clients {
    /// Pooled client negotiating h2 or HTTP/1.1.
    pub http: HttpClient,
    /// HTTP/1.1 only, for protocol upgrades such as WebSocket.
    pub h1: HttpClient,
    pub connector: Connector,
}

impl Clients {
    pub fn new(insecure: Arc<AtomicBool>) -> Result<Self, crate::Error> {
        let opened = Arc::new(AtomicU64::new(0));
        let connector = Connector {
            tls: Arc::new(TlsConfigs::new(&[b"h2", b"http/1.1"])?),
            insecure: insecure.clone(),
            opened: opened.clone(),
        };
        let h1_connector = Connector {
            tls: Arc::new(TlsConfigs::new(&[b"http/1.1"])?),
            insecure,
            opened,
        };
        let build = |c: Connector| {
            Client::builder(TokioExecutor::new())
                .pool_idle_timeout(Duration::from_secs(90))
                .pool_max_idle_per_host(64)
                .pool_timer(TokioTimer::new())
                .timer(TokioTimer::new())
                .http2_adaptive_window(true)
                .http2_keep_alive_interval(Duration::from_secs(30))
                .http2_keep_alive_while_idle(false)
                .build(c)
        };
        Ok(Self {
            http: build(connector.clone()),
            h1: build(h1_connector),
            connector,
        })
    }
}
