//! End-to-end tests: real sockets, a real TLS client that verifies the
//! certificates the proxy mints, and real origin servers.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto;
use proxyx_core::model::{FLAG_BLOCKED, FLAG_MOCKED, FLAG_TLS, FLAG_TUNNEL, FLAG_WEBSOCKET};
use proxyx_core::rules::Header;
use proxyx_core::{Action, Engine, Rule, Settings, State, view};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn origin_handler(req: Request<Incoming>) -> Result<Response<Full<Bytes>>, std::convert::Infallible> {
    let path = req.uri().path().to_owned();
    let version = format!("{:?}", req.version());
    let seen = req
        .headers()
        .get("x-injected")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let body = req.into_body().collect().await.unwrap().to_bytes();
    let res = match path.as_str() {
        "/gzip" => {
            use std::io::Write;
            let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            enc.write_all(br#"{"hello":"world"}"#).unwrap();
            Response::builder()
                .header("content-type", "application/json")
                .header("content-encoding", "gzip")
                .body(Full::new(Bytes::from(enc.finish().unwrap())))
                .unwrap()
        }
        "/big" => Response::new(Full::new(Bytes::from(vec![b'x'; 3 * 1024 * 1024]))),
        _ => Response::builder()
            .header("content-type", "text/plain")
            .header("x-version", version)
            .header("x-seen", seen)
            .header("x-origin", "1")
            .body(Full::new(Bytes::from(format!("{path}|{}", String::from_utf8_lossy(&body)))))
            .unwrap(),
    };
    Ok(res)
}

async fn spawn_origin(tls: bool) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let acceptor = tls.then(|| {
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = rcgen::CertificateParams::new(vec!["localhost".to_owned()])
            .unwrap()
            .self_signed(&key)
            .unwrap();
        let mut cfg = rustls::ServerConfig::builder_with_provider(proxyx_core::util::crypto_provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.der().clone()],
                rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into()),
            )
            .unwrap();
        cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        tokio_rustls::TlsAcceptor::from(Arc::new(cfg))
    });
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.unwrap();
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let builder = auto::Builder::new(TokioExecutor::new());
                match acceptor {
                    Some(a) => {
                        if let Ok(s) = a.accept(tcp).await {
                            let _ = builder.serve_connection(TokioIo::new(s), service_fn(origin_handler)).await;
                        }
                    }
                    None => {
                        let _ = builder.serve_connection(TokioIo::new(tcp), service_fn(origin_handler)).await;
                    }
                }
            });
        }
    });
    addr
}

struct Fixture {
    engine: Engine,
    proxy: SocketAddr,
    client: reqwest::Client,
    _dir: tempfile::TempDir,
}

async fn fixture(settings: Settings) -> Fixture {
    let _ = rustls::crypto::CryptoProvider::install_default((*proxyx_core::util::crypto_provider()).clone());
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(
        dir.path(),
        Settings {
            port: 0,
            insecure_upstream: true,
            ..settings
        },
    )
    .unwrap();
    let proxy = engine.start().await.unwrap();
    // The client trusts only the ProxyX root: every HTTPS request below
    // proves the minted leaf certificates really verify.
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("http://{proxy}")).unwrap())
        .tls_certs_only([reqwest::Certificate::from_pem(engine.ca().cert_pem().as_bytes()).unwrap()])
        .build()
        .unwrap();
    Fixture {
        engine,
        proxy,
        client,
        _dir: dir,
    }
}

/// Wait until the session reaches a final state.
async fn settled(engine: &Engine, id: u64) -> proxyx_core::Session {
    for _ in 0..200 {
        if let Some(s) = engine.store().get(id, |s| s.clone())
            && matches!(s.summary.state, State::Complete | State::Failed)
        {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("session {id} did not settle");
}

fn last_id(engine: &Engine) -> u64 {
    engine.store().summaries().last().expect("a session").id
}

#[tokio::test(flavor = "multi_thread")]
async fn plain_http() {
    let f = fixture(Settings::default()).await;
    let origin = spawn_origin(false).await;
    let res = f
        .client
        .post(format!("http://localhost:{}/echo?a=1", origin.port()))
        .body("ping")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.text().await.unwrap(), "/echo|ping");

    let s = settled(&f.engine, last_id(&f.engine)).await;
    assert_eq!(s.summary.method, "POST");
    assert_eq!(s.summary.path, "/echo?a=1");
    assert_eq!(s.summary.status, 200);
    assert_eq!(s.summary.state, State::Complete);
    assert_eq!(&s.req_body.data[..], b"ping");
    assert_eq!(&s.res_body.data[..], b"/echo|ping");
    assert_eq!(s.summary.flags & FLAG_TLS, 0);
    assert!(s.timing.connect.is_some());
    assert!(s.remote_addr.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn https_is_decrypted_over_h2() {
    let f = fixture(Settings::default()).await;
    let origin = spawn_origin(true).await;
    let url = format!("https://localhost:{}/gzip", origin.port());
    let res = f.client.get(&url).send().await.unwrap();
    assert_eq!(res.version(), reqwest::Version::HTTP_2, "client side negotiates h2");
    assert_eq!(res.text().await.unwrap(), r#"{"hello":"world"}"#);

    let s = settled(&f.engine, last_id(&f.engine)).await;
    assert_eq!(s.url, url);
    assert_ne!(s.summary.flags & FLAG_TLS, 0);
    assert_eq!(s.summary.proto, "HTTP/2", "upstream side negotiates h2");
    assert_eq!(s.summary.mime, "application/json");
    let tls = s.tls.as_ref().expect("tls info");
    assert_eq!(tls.alpn, "h2");
    assert!(s.timing.tls.is_some());
    let v = view::body_view(&s.res_body, &s.res_headers);
    assert_eq!(v.kind, "text");
    assert_eq!(v.text.as_deref(), Some(r#"{"hello":"world"}"#));

    // A second request reuses the upstream connection: no setup phases.
    f.client.get(format!("https://localhost:{}/again", origin.port())).send().await.unwrap();
    let s2 = settled(&f.engine, last_id(&f.engine)).await;
    assert!(s2.timing.connect.is_none());
    assert!(s2.timing.wait.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn large_body_streams_and_truncates_capture() {
    let f = fixture(Settings {
        body_cap: 1024 * 1024,
        ..Settings::default()
    })
    .await;
    let origin = spawn_origin(true).await;
    let res = f.client.get(format!("https://localhost:{}/big", origin.port())).send().await.unwrap();
    assert_eq!(res.bytes().await.unwrap().len(), 3 * 1024 * 1024, "client gets every byte");
    let s = settled(&f.engine, last_id(&f.engine)).await;
    assert_eq!(s.summary.res_size, 3 * 1024 * 1024);
    assert_eq!(s.res_body.data.len(), 1024 * 1024);
    assert!(s.res_body.truncated);
}

#[tokio::test(flavor = "multi_thread")]
async fn rules() {
    let f = fixture(Settings::default()).await;
    let origin = spawn_origin(false).await;
    let other = spawn_origin(false).await;
    let base = format!("http://localhost:{}", origin.port());
    let rule = |id: &str, pattern: &str, action: Action| Rule {
        id: id.into(),
        name: id.into(),
        enabled: true,
        pattern: pattern.into(),
        method: String::new(),
        action,
    };
    f.engine.set_rules(vec![
        rule("block", "*/blocked*", Action::Block),
        rule(
            "mock",
            "/mocked",
            Action::MapLocal {
                status: 418,
                headers: vec![],
                body: r#"{"mock":true}"#.into(),
            },
        ),
        rule(
            "rewrite",
            "*/rewrite",
            Action::Rewrite {
                req_set: vec![Header {
                    name: "x-injected".into(),
                    value: "yes".into(),
                }],
                req_remove: vec![],
                res_set: vec![Header {
                    name: "x-added".into(),
                    value: "1".into(),
                }],
                res_remove: vec!["x-origin".into()],
            },
        ),
        rule(
            "remote",
            "*/moved/*",
            Action::MapRemote {
                target: format!("http://127.0.0.1:{}/prefix", other.port()),
            },
        ),
    ]);

    let res = f.client.get(format!("{base}/blocked/x")).send().await.unwrap();
    assert_eq!(res.status(), 403);
    let s = settled(&f.engine, last_id(&f.engine)).await;
    assert_ne!(s.summary.flags & FLAG_BLOCKED, 0);

    let res = f.client.get(format!("{base}/mocked")).send().await.unwrap();
    assert_eq!(res.status(), 418);
    assert_eq!(res.headers()["content-type"], "application/json; charset=utf-8");
    assert_eq!(res.text().await.unwrap(), r#"{"mock":true}"#);
    let s = settled(&f.engine, last_id(&f.engine)).await;
    assert_ne!(s.summary.flags & FLAG_MOCKED, 0);
    assert_eq!(s.rule.as_deref(), Some("mock"));

    let res = f.client.get(format!("{base}/rewrite")).send().await.unwrap();
    assert_eq!(res.headers()["x-seen"], "yes");
    assert_eq!(res.headers()["x-added"], "1");
    assert!(res.headers().get("x-origin").is_none());

    let res = f.client.get(format!("{base}/moved/thing?q=1")).send().await.unwrap();
    assert_eq!(res.text().await.unwrap(), "/prefix/moved/thing|");
}

#[tokio::test(flavor = "multi_thread")]
async fn upstream_failure_is_reported() {
    let f = fixture(Settings::default()).await;
    // A port nothing listens on.
    let dead = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap();
    let res = f.client.get(format!("http://127.0.0.1:{}/", dead.port())).send().await.unwrap();
    assert_eq!(res.status(), 502);
    let s = settled(&f.engine, last_id(&f.engine)).await;
    assert_eq!(s.summary.state, State::Failed);
    assert!(s.summary.error.as_deref().unwrap().contains("could not connect"), "{:?}", s.summary.error);
}

async fn spawn_ws_echo() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                while let Some(Ok(msg)) = ws.next().await {
                    if msg.is_text() || msg.is_binary() {
                        ws.send(msg).await.unwrap();
                    }
                }
            });
        }
    });
    addr
}

async fn connect_through(proxy: SocketAddr, target: &str) -> TcpStream {
    let mut tcp = TcpStream::connect(proxy).await.unwrap();
    tcp.write_all(format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut buf = [0u8; 256];
    let n = tcp.read(&mut buf).await.unwrap();
    assert!(buf[..n].starts_with(b"HTTP/1.1 200"), "{}", String::from_utf8_lossy(&buf[..n]));
    tcp
}

#[tokio::test(flavor = "multi_thread")]
async fn websocket_messages_are_captured() {
    let f = fixture(Settings::default()).await;
    let origin = spawn_ws_echo().await;
    let target = format!("localhost:{}", origin.port());
    let tcp = connect_through(f.proxy, &target).await;
    let (mut ws, _) = tokio_tungstenite::client_async(format!("ws://{target}/socket"), tcp)
        .await
        .unwrap();
    ws.send("hello".into()).await.unwrap();
    assert_eq!(ws.next().await.unwrap().unwrap().into_text().unwrap().as_str(), "hello");
    ws.send(tokio_tungstenite::tungstenite::Message::binary(vec![1u8, 2, 3])).await.unwrap();
    assert_eq!(&ws.next().await.unwrap().unwrap().into_data()[..], &[1, 2, 3]);
    ws.close(None).await.unwrap();
    drop(ws);

    let s = settled(&f.engine, last_id(&f.engine)).await;
    assert_ne!(s.summary.flags & FLAG_WEBSOCKET, 0);
    assert_eq!(s.summary.status, 101);
    let texts: Vec<_> = s.ws.iter().filter(|m| m.kind == "text").collect();
    assert_eq!(texts.len(), 2);
    assert!(texts[0].out && !texts[1].out);
    assert_eq!(texts[0].data, "hello");
    assert_eq!(texts[1].data, "hello");
    assert!(s.ws.iter().any(|m| m.kind == "binary" && m.data == "AQID"));
    assert!(s.ws.iter().any(|m| m.kind == "close"));
}

#[tokio::test(flavor = "multi_thread")]
async fn bypassed_hosts_are_tunnelled_untouched() {
    let f = fixture(Settings {
        bypass: vec!["local*".into()],
        ..Settings::default()
    })
    .await;
    let origin = spawn_origin(true).await;
    // The client only trusts the ProxyX root, and the origin is self-signed:
    // a failed verification proves the proxy did not touch the stream.
    let err = f.client.get(format!("https://localhost:{}/x", origin.port())).send().await.unwrap_err();
    assert!(format!("{err:?}").to_lowercase().contains("certificate"), "{err:?}");
    let s = settled(&f.engine, last_id(&f.engine)).await;
    assert_ne!(s.summary.flags & FLAG_TUNNEL, 0);
    assert_eq!(s.summary.method, "CONNECT");
}

#[tokio::test(flavor = "multi_thread")]
async fn replay_and_export() {
    let f = fixture(Settings::default()).await;
    let origin = spawn_origin(false).await;
    f.client
        .post(format!("http://localhost:{}/again", origin.port()))
        .header("x-custom", "it's")
        .body("payload")
        .send()
        .await
        .unwrap();
    let first = settled(&f.engine, last_id(&f.engine)).await;

    let id = f.engine.replay(first.summary.id).unwrap();
    let again = settled(&f.engine, id).await;
    assert_eq!(again.summary.status, 200);
    assert_eq!(&again.res_body.data[..], b"/again|payload");

    let curl = proxyx_core::export::curl(&first);
    assert!(curl.contains("-X POST") && curl.contains("--data-raw 'payload'"), "{curl}");
    assert!(curl.contains(r"-H 'x-custom: it'\''s'"), "{curl}");

    let har = proxyx_core::export::har([&first, &again].into_iter());
    let entries = har["log"]["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["request"]["postData"]["text"], "payload");
    assert_eq!(entries[0]["response"]["content"]["text"], "/again|payload");
}

#[tokio::test(flavor = "multi_thread")]
async fn certificate_page_and_pause() {
    let f = fixture(Settings::default()).await;
    let res = f.client.get("http://proxyx.cert/cert").send().await.unwrap();
    assert!(res.text().await.unwrap().contains("BEGIN CERTIFICATE"));
    // Hitting the proxy port directly must not loop.
    let res = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .get(format!("http://{}/", f.proxy))
        .send()
        .await
        .unwrap();
    assert!(res.text().await.unwrap().contains("ProxyX"));
    assert!(f.engine.store().is_empty(), "own pages are not recorded");

    let origin = spawn_origin(false).await;
    f.engine.store().set_recording(false);
    let res = f.client.get(format!("http://localhost:{}/quiet", origin.port())).send().await.unwrap();
    assert_eq!(res.text().await.unwrap(), "/quiet|");
    assert!(f.engine.store().is_empty(), "nothing is captured while paused");
}

/// Throughput through the full pipeline, capture included. Run with:
/// `cargo test -p proxyx-core --release -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn throughput() {
    const WORKERS: usize = 64;
    const PER_WORKER: usize = 500;
    for tls in [false, true] {
        let f = fixture(Settings::default()).await;
        let origin = spawn_origin(tls).await;
        let scheme = if tls { "https" } else { "http" };
        let url = format!("{scheme}://localhost:{}/bench", origin.port());
        // Warm up: connections, certificate, pools.
        f.client.get(&url).send().await.unwrap().bytes().await.unwrap();
        let start = std::time::Instant::now();
        let mut tasks = Vec::new();
        for _ in 0..WORKERS {
            let client = f.client.clone();
            let url = url.clone();
            tasks.push(tokio::spawn(async move {
                for _ in 0..PER_WORKER {
                    let res = client.get(&url).send().await.unwrap();
                    assert_eq!(res.status(), 200);
                    res.bytes().await.unwrap();
                }
            }));
        }
        for t in tasks {
            t.await.unwrap();
        }
        let secs = start.elapsed().as_secs_f64();
        let total = WORKERS * PER_WORKER;
        println!(
            "{scheme}: {total} requests in {secs:.2}s = {:.0} req/s, {} sessions captured",
            total as f64 / secs,
            f.engine.store().len()
        );
        assert_eq!(f.engine.store().len(), total + 1);
    }
}
