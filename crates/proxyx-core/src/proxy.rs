//! The proxy engine: listener, CONNECT handling, TLS interception and the
//! request pipeline.

use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bytes::{Bytes, BytesMut};
use http::header::{self, HeaderMap, HeaderName, HeaderValue};
use http::{Method, Request, Response, StatusCode, Uri, Version};
use http_body::Body as _;
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use parking_lot::{Mutex, RwLock};
use regex::Regex;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::LazyConfigAcceptor;

use crate::Error;
use crate::ca::CertAuthority;
use crate::capture::{BoxError, CaptureBody, Captured};
use crate::model::*;
use crate::rules::{self, Action, Rule, RuleSet};
use crate::store::Store;
use crate::upstream::{Clients, ConnInfo, ProxyBody, connect_any};
use crate::util::Prefixed;
use crate::ws;

/// Host that always resolves to the proxy's own certificate page.
pub const MAGIC_HOST: &str = "proxyx.cert";

#[derive(Clone)]
struct Ctx {
    client: SocketAddr,
    /// The connection is a decrypted TLS tunnel.
    tls: bool,
    /// `host:port` of the enclosing CONNECT, if any.
    authority: Option<Arc<str>>,
}

struct Inner {
    store: Store,
    ca: CertAuthority,
    clients: Clients,
    server: auto::Builder<TokioExecutor>,
    settings: RwLock<Arc<Settings>>,
    rules: RwLock<Arc<RuleSet>>,
    bypass: RwLock<Arc<Vec<Regex>>>,
    insecure: Arc<AtomicBool>,
    listener: Mutex<Option<(SocketAddr, tokio::task::JoinHandle<()>)>>,
    port: AtomicU16,
    connections: AtomicU64,
}

#[derive(Clone)]
pub struct Engine(Arc<Inner>);

/// A request to send from the proxy itself (compose / replay).
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendSpec {
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Headers,
    #[serde(default)]
    pub body: String,
}

impl Engine {
    pub fn new(data_dir: &Path, settings: Settings) -> Result<Self, Error> {
        let ca = CertAuthority::load_or_create(data_dir)?;
        let insecure = Arc::new(AtomicBool::new(settings.insecure_upstream));
        let clients = Clients::new(insecure.clone())?;
        let mut server = auto::Builder::new(TokioExecutor::new());
        server
            .http1()
            .timer(TokioTimer::new())
            .header_read_timeout(Duration::from_secs(60))
            .max_buf_size(1024 * 1024);
        server
            .http2()
            .timer(TokioTimer::new())
            .adaptive_window(true)
            .max_concurrent_streams(512)
            .keep_alive_interval(Duration::from_secs(30));
        let store = Store::new();
        store.set_max_sessions(settings.max_sessions);
        let bypass = compile_bypass(&settings.bypass);
        Ok(Self(Arc::new(Inner {
            store,
            ca,
            clients,
            server,
            port: AtomicU16::new(0),
            settings: RwLock::new(Arc::new(settings)),
            rules: RwLock::new(Arc::new(RuleSet::empty())),
            bypass: RwLock::new(Arc::new(bypass)),
            insecure,
            listener: Mutex::new(None),
            connections: AtomicU64::new(0),
        })))
    }

    pub fn store(&self) -> &Store {
        &self.0.store
    }

    pub fn ca(&self) -> &CertAuthority {
        &self.0.ca
    }

    pub fn settings(&self) -> Arc<Settings> {
        self.0.settings.read().clone()
    }

    /// Apply new settings. A changed port or bind address takes effect on the
    /// next [`Engine::start`].
    pub fn set_settings(&self, settings: Settings) {
        self.0.insecure.store(settings.insecure_upstream, Ordering::Relaxed);
        self.0.store.set_max_sessions(settings.max_sessions);
        *self.0.bypass.write() = Arc::new(compile_bypass(&settings.bypass));
        *self.0.settings.write() = Arc::new(settings);
    }

    pub fn set_rules(&self, rules: Vec<Rule>) {
        *self.0.rules.write() = Arc::new(RuleSet::new(rules));
    }

    pub fn listen_addr(&self) -> Option<SocketAddr> {
        self.0.listener.lock().as_ref().map(|(a, _)| *a)
    }

    pub fn active_connections(&self) -> u64 {
        self.0.connections.load(Ordering::Relaxed)
    }

    /// Bind the listener and start accepting. Restarts if already running.
    pub async fn start(&self) -> Result<SocketAddr, Error> {
        self.stop();
        let settings = self.settings();
        let ip = if settings.allow_lan {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        } else {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        };
        let listener = TcpListener::bind((ip, settings.port))
            .await
            .map_err(|e| Error::Bind(settings.port, e.to_string()))?;
        let addr = listener.local_addr()?;
        self.0.port.store(addr.port(), Ordering::Relaxed);
        let inner = self.0.clone();
        let task = tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((tcp, peer)) => {
                        let _ = tcp.set_nodelay(true);
                        let inner = inner.clone();
                        tokio::spawn(async move {
                            inner.connections.fetch_add(1, Ordering::Relaxed);
                            let ctx = Ctx {
                                client: peer,
                                tls: false,
                                authority: None,
                            };
                            serve(inner.clone(), TokioIo::new(tcp), ctx).await;
                            inner.connections.fetch_sub(1, Ordering::Relaxed);
                        });
                    }
                    // Usually file-descriptor exhaustion: back off, keep serving.
                    Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                }
            }
        });
        *self.0.listener.lock() = Some((addr, task));
        Ok(addr)
    }

    pub fn stop(&self) {
        if let Some((_, task)) = self.0.listener.lock().take() {
            task.abort();
        }
    }

    /// Send a request from the proxy and record it like any other session.
    pub fn send(&self, spec: SendSpec) -> Result<u64, Error> {
        self.dispatch(&spec.method, &spec.url, &spec.headers, Bytes::from(spec.body))
    }

    /// Re-send a captured request unchanged.
    pub fn replay(&self, id: u64) -> Result<u64, Error> {
        let (method, url, headers, body) = self
            .0
            .store
            .get(id, |s| {
                (
                    s.summary.method.clone(),
                    s.url.clone(),
                    s.req_headers.clone(),
                    s.req_body.data.clone(),
                )
            })
            .ok_or(Error::NotFound)?;
        if method == "CONNECT" {
            return Err(Error::Invalid("a tunnel cannot be replayed".into()));
        }
        self.dispatch(&method, &url, &headers, body)
    }

    fn dispatch(&self, method: &str, url: &str, headers: &Headers, body: Bytes) -> Result<u64, Error> {
        let uri: Uri = url.trim().parse().map_err(|e| Error::Invalid(format!("invalid URL: {e}")))?;
        let tls = match uri.scheme_str() {
            Some("https") => true,
            Some("http") => false,
            _ => return Err(Error::Invalid("URL must start with http:// or https://".into())),
        };
        if uri.authority().is_none() {
            return Err(Error::Invalid("URL has no host".into()));
        }
        let method = Method::from_bytes(method.trim().to_ascii_uppercase().as_bytes())
            .map_err(|_| Error::Invalid("invalid method".into()))?;
        let mut req = Request::new(Full::new(body).map_err(|e| match e {}).boxed());
        *req.method_mut() = method;
        *req.uri_mut() = uri;
        for (k, v) in headers {
            let name = k.trim().to_ascii_lowercase();
            // Framing headers are recomputed for the new request.
            if matches!(name.as_str(), "content-length" | "transfer-encoding" | "host" | "connection")
                || name.starts_with(':')
            {
                continue;
            }
            if let (Ok(n), Ok(v)) = (HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_str(v)) {
                req.headers_mut().append(n, v);
            }
        }
        let id = self.0.store.next_id();
        let inner = self.0.clone();
        let ctx = Ctx {
            client: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            tls,
            authority: None,
        };
        tokio::spawn(async move {
            let res = process(inner, ctx, req, FLAG_REPLAY, Some(id)).await;
            // Read the body to its end so the capture completes, without
            // holding on to it: the response may be an endless stream.
            let mut body = res.into_body();
            while let Some(frame) = body.frame().await {
                if frame.is_err() {
                    break;
                }
            }
        });
        Ok(id)
    }
}

fn compile_bypass(patterns: &[String]) -> Vec<Regex> {
    patterns
        .iter()
        .filter(|p| !p.trim().is_empty())
        .filter_map(|p| {
            let body = p.trim().split('*').map(regex::escape).collect::<Vec<_>>().join(".*");
            Regex::new(&format!("(?i)^{body}$")).ok()
        })
        .collect()
}

async fn serve<I>(inner: Arc<Inner>, io: I, ctx: Ctx)
where
    I: hyper::rt::Read + hyper::rt::Write + Unpin + Send + 'static,
{
    let svc_inner = inner.clone();
    let svc = service_fn(move |req: Request<Incoming>| handle(svc_inner.clone(), ctx.clone(), req));
    // Errors here are client disconnects and protocol noise, not ours to report.
    let _ = inner.server.serve_connection_with_upgrades(io, svc).await;
}

async fn handle(
    inner: Arc<Inner>,
    ctx: Ctx,
    req: Request<Incoming>,
) -> Result<Response<ProxyBody>, Infallible> {
    if req.method() == Method::CONNECT {
        return Ok(if ctx.authority.is_none() {
            connect(inner, ctx, req)
        } else {
            text_response(StatusCode::METHOD_NOT_ALLOWED, "Nested CONNECT is not supported")
        });
    }
    let req = req.map(|b| b.map_err(BoxError::from).boxed());
    Ok(process(inner, ctx, req, 0, None).await)
}

fn connect(inner: Arc<Inner>, ctx: Ctx, req: Request<Incoming>) -> Response<ProxyBody> {
    let Some(authority) = req.uri().authority().cloned() else {
        return text_response(StatusCode::BAD_REQUEST, "CONNECT needs host:port");
    };
    let host = authority.host().trim_start_matches('[').trim_end_matches(']').to_owned();
    let port = authority.port_u16().unwrap_or(443);
    tokio::spawn(async move {
        if let Ok(upgraded) = hyper::upgrade::on(req).await {
            tunnel(inner, ctx, TokioIo::new(upgraded), host, port).await;
        }
    });
    Response::new(empty())
}

async fn tunnel<I>(inner: Arc<Inner>, ctx: Ctx, mut io: I, host: String, port: u16)
where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    if inner.is_self(&host, port) {
        return;
    }
    if let Err(reason) = inner.allowed(&ctx, &host, port).await {
        return inner.tunnel_failed(&ctx, &host, port, reason);
    }
    let decrypt = inner.settings.read().decrypt && !inner.bypass.read().iter().any(|re| re.is_match(&host));
    if !decrypt {
        return raw_tunnel(inner, ctx, io, Bytes::new(), host, port).await;
    }

    // Look at the first bytes to tell TLS from plain HTTP from anything else.
    let mut buf = BytesMut::with_capacity(2048);
    match tokio::time::timeout(Duration::from_secs(10), io.read_buf(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => {}
        Ok(_) => return,
        // The server speaks first (SMTP, SSH, ...): relay without looking.
        Err(_) => return raw_tunnel(inner, ctx, io, Bytes::new(), host, port).await,
    }
    let head = buf.freeze();
    let authority: Arc<str> = format!("{host}:{port}").into();

    if head[0] == 0x16 {
        let io = Prefixed::new(head, io);
        let acceptor = LazyConfigAcceptor::new(rustls::server::Acceptor::default(), io);
        let start = match tokio::time::timeout(Duration::from_secs(15), acceptor).await {
            Ok(Ok(s)) => s,
            _ => return,
        };
        let name = start.client_hello().server_name().map(str::to_owned).unwrap_or_else(|| host.clone());
        let config = match inner.ca.server_config(&name) {
            Ok(c) => c,
            Err(e) => return inner.tunnel_failed(&ctx, &host, port, e.to_string()),
        };
        match start.into_stream(config).await {
            Ok(tls) => {
                let ctx = Ctx {
                    client: ctx.client,
                    tls: true,
                    authority: Some(authority),
                };
                serve(inner, TokioIo::new(tls), ctx).await;
            }
            Err(e) => inner.tunnel_failed(
                &ctx,
                &host,
                port,
                format!(
                    "TLS handshake with the client failed ({e}). The client does not trust the \
                     ProxyX root certificate, or it pins its own. Install the certificate, or add \
                     this host to the bypass list."
                ),
            ),
        }
    } else if looks_like_http(&head) {
        let ctx = Ctx {
            client: ctx.client,
            tls: false,
            authority: Some(authority),
        };
        serve(inner, TokioIo::new(Prefixed::new(head, io)), ctx).await;
    } else {
        raw_tunnel(inner, ctx, io, head, host, port).await;
    }
}

fn looks_like_http(head: &[u8]) -> bool {
    const METHODS: [&[u8]; 9] = [
        b"GET ", b"POST ", b"PUT ", b"HEAD ", b"DELETE ", b"OPTIONS ", b"PATCH ", b"TRACE ", b"PRI * ",
    ];
    METHODS.iter().any(|m| head.starts_with(m))
}

async fn raw_tunnel<I>(inner: Arc<Inner>, ctx: Ctx, mut io: I, head: Bytes, host: String, port: u16)
where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let t0 = Instant::now();
    let id = inner.store.recording().then(|| {
        let id = inner.store.next_id();
        let mut s = inner.blank_session(id, &ctx, "CONNECT", "https", &format!("{host}:{port}"), "");
        s.url = format!("{host}:{port}");
        s.summary.flags |= FLAG_TUNNEL;
        s.summary.proto = "Tunnel".into();
        inner.store.insert(s);
        id
    });
    let fail = |msg: String| {
        if let Some(id) = id {
            inner.store.update(id, |s| {
                s.summary.state = State::Failed;
                s.summary.error = Some(msg);
                s.summary.duration = ms(t0);
            });
        }
    };

    let addrs: Vec<SocketAddr> = match tokio::net::lookup_host((host.as_str(), port)).await {
        Ok(a) => a.collect(),
        Err(e) => return fail(format!("DNS lookup for {host} failed: {e}")),
    };
    let (mut upstream, remote) = match connect_any(&addrs).await {
        Ok(v) => v,
        Err(e) => return fail(format!("could not connect to {host}:{port}: {e}")),
    };
    let _ = upstream.set_nodelay(true);
    if let Some(id) = id {
        inner.store.update(id, |s| {
            s.remote_addr = Some(remote.to_string());
            s.summary.state = State::Receiving;
            s.summary.status = 200;
            s.timing.connect = Some(ms(t0));
        });
    }
    if !head.is_empty() && upstream.write_all(&head).await.is_err() {
        return fail("upstream closed the connection".into());
    }
    let (up, down) = tokio::io::copy_bidirectional(&mut io, &mut upstream)
        .await
        .unwrap_or((0, 0));
    if let Some(id) = id {
        inner.store.update(id, |s| {
            s.summary.req_size = up + head.len() as u64;
            s.summary.res_size = down;
            s.summary.state = State::Complete;
            s.summary.duration = ms(t0);
        });
    }
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

fn empty() -> ProxyBody {
    Empty::<Bytes>::new().map_err(|e| match e {}).boxed()
}

fn full(data: impl Into<Bytes>) -> ProxyBody {
    Full::new(data.into()).map_err(|e| match e {}).boxed()
}

fn text_response(status: StatusCode, msg: &str) -> Response<ProxyBody> {
    let mut res = Response::new(full(format!("ProxyX: {msg}\n")));
    *res.status_mut() = status;
    res.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    res
}

fn headers_vec(h: &HeaderMap) -> Headers {
    h.iter()
        .map(|(k, v)| (k.as_str().to_owned(), String::from_utf8_lossy(v.as_bytes()).into_owned()))
        .collect()
}

fn mime_of(h: &HeaderMap) -> String {
    h.get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or("").trim().to_ascii_lowercase())
        .unwrap_or_default()
}

fn version_name(v: Version) -> &'static str {
    match v {
        Version::HTTP_09 => "HTTP/0.9",
        Version::HTTP_10 => "HTTP/1.0",
        Version::HTTP_11 => "HTTP/1.1",
        Version::HTTP_2 => "HTTP/2",
        Version::HTTP_3 => "HTTP/3",
        _ => "HTTP",
    }
}

fn has_token(h: &HeaderMap, name: HeaderName, token: &str) -> bool {
    h.get_all(name)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|t| t.trim().eq_ignore_ascii_case(token))
}

/// Remove headers that describe one hop and must not be forwarded.
fn strip_hop_headers(h: &mut HeaderMap, upgrade: bool) {
    h.remove("proxy-connection");
    h.remove(header::PROXY_AUTHORIZATION);
    h.remove("keep-alive");
    if upgrade {
        return;
    }
    let listed: Vec<HeaderName> = h
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|t| HeaderName::from_bytes(t.trim().as_bytes()).ok())
        .collect();
    for name in listed {
        h.remove(name);
    }
    h.remove(header::CONNECTION);
    h.remove(header::TRANSFER_ENCODING);
    h.remove(header::UPGRADE);
    if h.get(header::TE).is_some_and(|v| v.as_bytes() != b"trailers") {
        h.remove(header::TE);
    }
}

fn apply_headers(h: &mut HeaderMap, set: &[rules::Header], remove: &[String]) {
    for name in remove {
        if let Ok(n) = HeaderName::from_bytes(name.trim().as_bytes()) {
            h.remove(n);
        }
    }
    for item in set {
        if let (Ok(n), Ok(v)) = (
            HeaderName::from_bytes(item.name.trim().as_bytes()),
            HeaderValue::from_str(&item.value),
        ) {
            h.insert(n, v);
        }
    }
}

/// Marks a session failed if the handler is dropped before a response head
/// arrives, which is what hyper does when the client goes away.
struct Pending {
    inner: Arc<Inner>,
    id: Option<u64>,
    t0: Instant,
}

impl Pending {
    fn settle(&mut self) -> Option<u64> {
        self.id.take()
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            let d = ms(self.t0);
            self.inner.store.update(id, |s| {
                s.summary.state = State::Failed;
                s.summary.error = Some("The client closed the connection before a response arrived".into());
                s.summary.duration = d;
            });
        }
    }
}

impl Inner {
    fn blank_session(&self, id: u64, ctx: &Ctx, method: &str, scheme: &str, host: &str, path: &str) -> Session {
        Session {
            summary: Summary {
                id,
                ts: now_ms(),
                method: method.to_owned(),
                scheme: scheme.to_owned(),
                host: host.to_owned(),
                path: path.to_owned(),
                status: 0,
                mime: String::new(),
                req_size: 0,
                res_size: 0,
                duration: -1.0,
                state: State::Pending,
                proto: String::new(),
                flags: if ctx.tls { FLAG_TLS } else { 0 },
                msgs: 0,
                error: None,
            },
            url: String::new(),
            req_headers: Vec::new(),
            res_headers: Vec::new(),
            req_body: Body::default(),
            res_body: Body::default(),
            req_version: String::new(),
            res_version: String::new(),
            client_addr: ctx.client.to_string(),
            remote_addr: None,
            timing: Timing::default(),
            tls: None,
            rule: None,
            ws: Vec::new(),
            ws_bytes: 0,
        }
    }

    fn tunnel_failed(&self, ctx: &Ctx, host: &str, port: u16, error: String) {
        if !self.store.recording() {
            return;
        }
        let id = self.store.next_id();
        let mut s = self.blank_session(id, ctx, "CONNECT", "https", &format!("{host}:{port}"), "");
        s.url = format!("{host}:{port}");
        s.summary.state = State::Failed;
        s.summary.error = Some(error);
        s.summary.duration = 0.0;
        s.summary.proto = "TLS".into();
        self.store.insert(s);
    }

    fn is_self(&self, host: &str, port: u16) -> bool {
        if host.eq_ignore_ascii_case(MAGIC_HOST) {
            return true;
        }
        if port != self.port.load(Ordering::Relaxed) {
            return false;
        }
        host.eq_ignore_ascii_case("localhost")
            || host.parse::<IpAddr>().is_ok_and(|ip| {
                ip.is_loopback() || ip.is_unspecified() || crate::util::local_ip() == Some(ip)
            })
    }

    /// Devices on the network may use the proxy to reach the outside world,
    /// but not services that listen only on this computer's loopback
    /// interface (databases, debuggers, admin panels).
    async fn allowed(&self, ctx: &Ctx, host: &str, port: u16) -> Result<(), String> {
        if ctx.client.ip().is_loopback() {
            return Ok(());
        }
        let local = |ip: IpAddr| ip.is_loopback() || ip.is_unspecified();
        let refused = match host.parse::<IpAddr>() {
            Ok(ip) => local(ip),
            Err(_) => match tokio::net::lookup_host((host, port)).await {
                Ok(mut addrs) => addrs.any(|a| local(a.ip())),
                // Let the request fail later with a proper DNS error.
                Err(_) => false,
            },
        };
        if refused {
            Err(format!("{host} is only reachable from the computer running ProxyX"))
        } else {
            Ok(())
        }
    }

    /// Pages served by the proxy itself: certificate download and help.
    fn local_page(&self, path: &str) -> Response<ProxyBody> {
        let path = path.split('?').next().unwrap_or("/");
        if matches!(path, "/cert" | "/proxyx-ca.pem" | "/proxyx-ca.crt" | "/ssl") {
            let mut res = Response::new(full(self.ca.cert_pem().to_owned()));
            let h = res.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/x-x509-ca-cert"));
            h.insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static("attachment; filename=\"proxyx-ca.pem\""),
            );
            return res;
        }
        let mut res = Response::new(full(include_str!("landing.html")));
        res.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
        res
    }
}

/// The request pipeline shared by proxied traffic and replays.
async fn process(
    inner: Arc<Inner>,
    ctx: Ctx,
    mut req: Request<ProxyBody>,
    extra_flags: u16,
    forced_id: Option<u64>,
) -> Response<ProxyBody> {
    let t0 = Instant::now();
    let scheme = if ctx.tls { "https" } else { "http" };

    // Work out the absolute URL.
    let authority = req
        .uri()
        .authority()
        .map(|a| a.as_str().to_owned())
        .or_else(|| {
            req.headers()
                .get(header::HOST)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        })
        .or_else(|| ctx.authority.as_deref().map(str::to_owned));
    let Some(authority) = authority else {
        return text_response(StatusCode::BAD_REQUEST, "request has no host");
    };
    let default_port = if ctx.tls { 443 } else { 80 };
    let authority = authority
        .strip_suffix(&format!(":{default_port}"))
        .map(str::to_owned)
        .unwrap_or(authority);
    let path = req.uri().path_and_query().map(|p| p.as_str()).unwrap_or("/");
    let path = if path.starts_with('/') { path.to_owned() } else { "/".to_owned() };
    let mut uri = match Uri::builder()
        .scheme(scheme)
        .authority(authority.as_str())
        .path_and_query(path.as_str())
        .build()
    {
        Ok(u) => u,
        Err(_) => return text_response(StatusCode::BAD_REQUEST, "malformed request target"),
    };
    let host = uri.host().unwrap_or("").trim_start_matches('[').trim_end_matches(']').to_owned();
    let port = uri.port_u16().unwrap_or(default_port);

    // A request aimed at the proxy itself: serve our own pages, never loop.
    let direct = ctx.authority.is_none() && req.uri().authority().is_none() && forced_id.is_none();
    if direct || inner.is_self(&host, port) {
        return inner.local_page(&path);
    }

    if let Err(reason) = inner.allowed(&ctx, &host, port).await {
        return text_response(StatusCode::FORBIDDEN, &reason);
    }

    let method = req.method().clone();
    let url = uri.to_string();
    let rules = inner.rules.read().clone();
    let plan = rules.plan(method.as_str(), &url);

    for rule in &plan.rewrites {
        if let Action::Rewrite { req_set, req_remove, .. } = &rule.action {
            apply_headers(req.headers_mut(), req_set, req_remove);
        }
    }

    // An h2 client may split cookies over several fields; HTTP/1.1 wants one.
    if req.version() == Version::HTTP_2 && req.headers().get_all(header::COOKIE).iter().count() > 1 {
        let joined = req
            .headers()
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .collect::<Vec<_>>()
            .join("; ");
        if let Ok(v) = HeaderValue::from_str(&joined) {
            req.headers_mut().insert(header::COOKIE, v);
        }
    }

    let is_upgrade = req.version() == Version::HTTP_11
        && req.headers().contains_key(header::UPGRADE)
        && has_token(req.headers(), header::CONNECTION, "upgrade");

    let cap = inner.settings.read().body_cap;
    let id = forced_id.or_else(|| inner.store.recording().then(|| inner.store.next_id()));
    if let Some(id) = id {
        let mut s = inner.blank_session(id, &ctx, method.as_str(), scheme, &authority, &path);
        s.url = url.clone();
        s.req_headers = headers_vec(req.headers());
        s.req_version = version_name(req.version()).to_owned();
        s.summary.flags |= extra_flags;
        if !plan.is_empty() {
            s.summary.flags |= FLAG_RULE;
            s.rule = plan.names().or_else(|| Some("Delay".into()));
        }
        inner.store.insert(s);
    }
    let mut pending = Pending {
        inner: inner.clone(),
        id,
        t0,
    };

    if plan.delay_ms > 0 {
        tokio::time::sleep(Duration::from_millis(plan.delay_ms.min(600_000))).await;
    }

    // Rules that answer or redirect the request.
    if let Some(rule) = plan.terminal {
        match &rule.action {
            Action::Block => {
                let res = text_response(StatusCode::FORBIDDEN, &format!("blocked by rule \"{}\"", rule.name));
                if let Some(id) = pending.settle() {
                    inner.store.update(id, |s| {
                        s.summary.flags |= FLAG_BLOCKED;
                        s.summary.status = 403;
                        s.summary.state = State::Complete;
                        s.summary.duration = ms(t0);
                        s.res_headers = headers_vec(res.headers());
                    });
                }
                return res;
            }
            Action::MapLocal { status, headers, body } => {
                let body = Bytes::from(body.clone());
                let mut res = Response::new(full(body.clone()));
                *res.status_mut() = StatusCode::from_u16(*status).unwrap_or(StatusCode::OK);
                apply_headers(res.headers_mut(), headers, &[]);
                if !res.headers().contains_key(header::CONTENT_TYPE) {
                    let guess = if body.first().is_some_and(|b| *b == b'{' || *b == b'[') {
                        "application/json; charset=utf-8"
                    } else {
                        "text/plain; charset=utf-8"
                    };
                    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(guess));
                }
                if let Some(id) = pending.settle() {
                    inner.store.update(id, |s| {
                        s.summary.flags |= FLAG_MOCKED;
                        s.summary.status = res.status().as_u16();
                        s.summary.mime = mime_of(res.headers());
                        s.summary.state = State::Complete;
                        s.summary.duration = ms(t0);
                        s.summary.res_size = body.len() as u64;
                        s.res_headers = headers_vec(res.headers());
                        s.res_body = Body {
                            size: body.len() as u64,
                            data: body,
                            truncated: false,
                        };
                    });
                }
                return res;
            }
            Action::MapRemote { target } => match rules::map_remote(&uri, target) {
                Ok(u) => uri = u,
                Err(e) => return inner.fail(&mut pending, t0, format!("Map Remote rule \"{}\": {e}", rule.name)),
            },
            _ => {}
        }
    }

    let client_upgrade = is_upgrade.then(|| hyper::upgrade::on(&mut req));
    let (mut parts, body) = req.into_parts();
    strip_hop_headers(&mut parts.headers, is_upgrade);
    parts.headers.remove(header::HOST);

    let body: ProxyBody = match id {
        Some(id) if !body.is_end_stream() => {
            let inner = inner.clone();
            CaptureBody::new(body, cap, move |c: Captured| {
                inner.store.update(id, |s| {
                    s.summary.req_size = c.size;
                    s.req_body = Body {
                        data: c.data,
                        size: c.size,
                        truncated: c.truncated,
                    };
                });
            })
            .boxed()
        }
        _ => body,
    };

    let mut out = Request::new(body);
    *out.method_mut() = parts.method;
    *out.uri_mut() = uri;
    *out.headers_mut() = parts.headers;

    let client = if is_upgrade { &inner.clients.h1 } else { &inner.clients.http };
    let mut res = match client.request(out).await {
        Ok(r) => r,
        Err(e) => return inner.fail(&mut pending, t0, root_cause(&e)),
    };
    let wait = ms(t0);
    let info = res.extensions().get::<ConnInfo>().cloned();

    for rule in &plan.rewrites {
        if let Action::Rewrite { res_set, res_remove, .. } = &rule.action {
            apply_headers(res.headers_mut(), res_set, res_remove);
        }
    }

    let switching = is_upgrade && res.status() == StatusCode::SWITCHING_PROTOCOLS;
    let id = pending.settle();
    if let Some(id) = id {
        let status = res.status().as_u16();
        let headers = headers_vec(res.headers());
        let mime = mime_of(res.headers());
        let version = version_name(res.version());
        inner.store.update(id, |s| {
            s.summary.status = status;
            s.summary.mime = mime;
            s.summary.state = State::Receiving;
            s.summary.proto = if switching { "WebSocket".into() } else { version.into() };
            if switching {
                s.summary.flags |= FLAG_WEBSOCKET;
            }
            s.res_headers = headers;
            s.res_version = version.into();
            s.timing.wait = Some(wait);
            if let Some(info) = &info {
                s.remote_addr = Some(info.remote.to_string());
                s.tls = info.tls.clone();
                // Connection setup is charged to the first request that used it.
                if !info.reported.swap(true, Ordering::Relaxed) {
                    s.timing.dns = Some(info.dns_ms);
                    s.timing.connect = Some(info.connect_ms);
                    s.timing.tls = info.tls_ms;
                }
            }
        });
    }

    if switching {
        let upstream_upgrade = hyper::upgrade::on(&mut res);
        let ext = res
            .headers()
            .get("sec-websocket-extensions")
            .and_then(|v| v.to_str().ok())
            .map(ws::Extensions::parse)
            .unwrap_or_default();
        if let Some(client_upgrade) = client_upgrade {
            let inner = inner.clone();
            tokio::spawn(async move {
                let (Ok(c), Ok(u)) = tokio::join!(client_upgrade, upstream_upgrade) else {
                    if let Some(id) = id {
                        inner.store.update(id, |s| {
                            s.summary.state = State::Failed;
                            s.summary.error = Some("WebSocket upgrade did not complete".into());
                            s.summary.duration = ms(t0);
                        });
                    }
                    return;
                };
                relay_websocket(inner, id, t0, TokioIo::new(c), TokioIo::new(u), ext).await;
            });
        }
        let (parts, _) = res.into_parts();
        let mut out = Response::new(empty());
        *out.status_mut() = parts.status;
        *out.headers_mut() = parts.headers;
        return out;
    }

    let (mut parts, body) = res.into_parts();
    strip_hop_headers(&mut parts.headers, false);
    let ended = body.is_end_stream();
    let body: ProxyBody = match id {
        Some(id) if !ended => {
            let inner = inner.clone();
            CaptureBody::new(body, cap, move |c: Captured| {
                inner.store.update(id, |s| {
                    let total = ms(t0);
                    s.summary.res_size = c.size;
                    s.summary.duration = total;
                    s.timing.receive = Some((total - wait).max(0.0));
                    if c.complete {
                        s.summary.state = State::Complete;
                    } else {
                        s.summary.state = State::Failed;
                        s.summary.error = Some(
                            c.error
                                .map(|e| format!("The response was cut short: {e}"))
                                .unwrap_or_else(|| "The transfer was interrupted before the response finished".into()),
                        );
                    }
                    s.res_body = Body {
                        data: c.data,
                        size: c.size,
                        truncated: c.truncated,
                    };
                });
            })
            .boxed()
        }
        Some(id) => {
            inner.store.update(id, |s| {
                s.summary.state = State::Complete;
                s.summary.duration = ms(t0);
                s.timing.receive = Some(0.0);
            });
            empty()
        }
        None => body.map_err(BoxError::from).boxed(),
    };

    let mut out = Response::new(body);
    *out.status_mut() = parts.status;
    *out.headers_mut() = parts.headers;
    out
}

impl Inner {
    fn fail(&self, pending: &mut Pending, t0: Instant, msg: String) -> Response<ProxyBody> {
        if let Some(id) = pending.settle() {
            self.store.update(id, |s| {
                s.summary.state = State::Failed;
                s.summary.error = Some(msg.clone());
                s.summary.duration = ms(t0);
            });
        }
        text_response(StatusCode::BAD_GATEWAY, &msg)
    }
}

/// The innermost error message: hyper wraps the useful part several layers deep.
fn root_cause(e: &(dyn std::error::Error + 'static)) -> String {
    let mut cur = e;
    while let Some(next) = cur.source() {
        cur = next;
    }
    let msg = cur.to_string();
    if msg.is_empty() { e.to_string() } else { msg }
}

async fn relay_websocket<C, U>(inner: Arc<Inner>, id: Option<u64>, t0: Instant, client: C, upstream: U, ext: ws::Extensions)
where
    C: AsyncRead + AsyncWrite + Unpin,
    U: AsyncRead + AsyncWrite + Unpin,
{
    const MAX_MESSAGES: usize = 10_000;
    /// Message payload kept per connection; later messages are only counted.
    const MAX_BYTES: usize = 64 * 1024 * 1024;
    let (cr, cw) = tokio::io::split(client);
    let (ur, uw) = tokio::io::split(upstream);

    let observer = |out: bool, reset: bool| {
        let inner = inner.clone();
        let mut parser = ws::Parser::new(ext.deflate, reset);
        move |chunk: &[u8]| {
            let Some(id) = id else { return };
            let mut batch = Vec::new();
            parser.feed(chunk, &mut |m| batch.push(m));
            if batch.is_empty() {
                return;
            }
            let t = ms(t0);
            inner.store.update(id, |s| {
                for m in batch {
                    if out {
                        s.summary.req_size += m.size;
                    } else {
                        s.summary.res_size += m.size;
                    }
                    s.summary.msgs += 1;
                    if s.ws.len() < MAX_MESSAGES && s.ws_bytes < MAX_BYTES {
                        s.ws_bytes += m.data.len();
                        s.ws.push(WsMessage {
                            t,
                            out,
                            kind: m.kind,
                            size: m.size,
                            data: m.data,
                            truncated: m.truncated,
                        });
                    }
                }
            });
        }
    };

    let up = ws::pump(cr, uw, observer(true, ext.client_no_context_takeover));
    let down = ws::pump(ur, cw, observer(false, ext.server_no_context_takeover));
    tokio::pin!(up, down);
    // When one side closes, give the other a moment to flush its close frame.
    tokio::select! {
        _ = &mut up => { let _ = tokio::time::timeout(Duration::from_secs(3), &mut down).await; }
        _ = &mut down => { let _ = tokio::time::timeout(Duration::from_secs(3), &mut up).await; }
    }
    if let Some(id) = id {
        inner.store.update(id, |s| {
            s.summary.state = State::Complete;
            s.summary.duration = ms(t0);
        });
    }
}

/// Connect to `addr` to check that something is listening.
pub async fn port_in_use(port: u16) -> bool {
    TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.is_ok()
}
