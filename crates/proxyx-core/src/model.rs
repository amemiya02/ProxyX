//! Wire types shared between the engine and any front end.

use bytes::Bytes;
use serde::{Deserialize, Serialize};

pub const FLAG_TLS: u16 = 1;
pub const FLAG_RULE: u16 = 1 << 1;
pub const FLAG_MOCKED: u16 = 1 << 2;
pub const FLAG_REPLAY: u16 = 1 << 3;
pub const FLAG_WEBSOCKET: u16 = 1 << 4;
pub const FLAG_BLOCKED: u16 = 1 << 5;
pub const FLAG_TUNNEL: u16 = 1 << 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Request sent, no response head yet.
    Pending,
    /// Response head received, body still streaming (or socket still open).
    Receiving,
    Complete,
    Failed,
}

/// The row shown in the session list. Kept small: it is cloned on every update
/// and streamed to the UI in batches.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: u64,
    /// Start time, milliseconds since the Unix epoch.
    pub ts: f64,
    pub method: String,
    pub scheme: String,
    pub host: String,
    pub path: String,
    /// 0 until a response head arrives.
    pub status: u16,
    pub mime: String,
    pub req_size: u64,
    pub res_size: u64,
    /// Total duration in milliseconds; negative while in flight.
    pub duration: f64,
    pub state: State,
    pub proto: String,
    pub flags: u16,
    /// WebSocket message count.
    pub msgs: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timing {
    /// Each phase in milliseconds; `None` when the phase did not happen
    /// (for example on a reused connection).
    pub dns: Option<f64>,
    pub connect: Option<f64>,
    pub tls: Option<f64>,
    /// Request head received by the proxy until the response head arrived.
    pub wait: Option<f64>,
    /// Response head until the last body byte.
    pub receive: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TlsInfo {
    pub version: String,
    pub cipher: String,
    pub alpn: String,
}

#[derive(Clone, Debug, Default)]
pub struct Body {
    pub data: Bytes,
    /// Bytes that went over the wire; larger than `data.len()` when truncated.
    pub size: u64,
    pub truncated: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WsMessage {
    /// Milliseconds since the session started.
    pub t: f64,
    /// `true` when sent by the client.
    pub out: bool,
    /// "text", "binary", "ping", "pong" or "close".
    pub kind: &'static str,
    pub size: u64,
    /// Text payload, or base64 for binary; possibly cut short.
    pub data: String,
    pub truncated: bool,
}

pub type Headers = Vec<(String, String)>;

#[derive(Clone, Debug)]
pub struct Session {
    pub summary: Summary,
    pub url: String,
    pub req_headers: Headers,
    pub res_headers: Headers,
    pub req_body: Body,
    pub res_body: Body,
    pub req_version: String,
    pub res_version: String,
    pub client_addr: String,
    pub remote_addr: Option<String>,
    pub timing: Timing,
    pub tls: Option<TlsInfo>,
    pub rule: Option<String>,
    pub ws: Vec<WsMessage>,
    /// Bytes held by `ws`, counted against the store's memory budget.
    pub ws_bytes: usize,
}

/// Everything the detail pane needs except body bytes.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    #[serde(flatten)]
    pub summary: Summary,
    pub url: String,
    pub req_headers: Headers,
    pub res_headers: Headers,
    pub req_version: String,
    pub res_version: String,
    pub client_addr: String,
    pub remote_addr: Option<String>,
    pub timing: Timing,
    pub tls: Option<TlsInfo>,
    pub rule: Option<String>,
    pub req_truncated: bool,
    pub res_truncated: bool,
}

impl Session {
    /// Captured payload bytes this session keeps in memory.
    pub fn held(&self) -> usize {
        self.req_body.data.len() + self.res_body.data.len() + self.ws_bytes
    }

    pub fn detail(&self) -> Detail {
        Detail {
            summary: self.summary.clone(),
            url: self.url.clone(),
            req_headers: self.req_headers.clone(),
            res_headers: self.res_headers.clone(),
            req_version: self.req_version.clone(),
            res_version: self.res_version.clone(),
            client_addr: self.client_addr.clone(),
            remote_addr: self.remote_addr.clone(),
            timing: self.timing.clone(),
            tls: self.tls.clone(),
            rule: self.rule.clone(),
            req_truncated: self.req_body.truncated,
            res_truncated: self.res_body.truncated,
        }
    }

    pub fn header<'a>(headers: &'a Headers, name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    Upsert(Summary),
    Removed(Vec<u64>),
    Cleared,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub port: u16,
    /// Listen on every interface so phones and other machines can connect.
    pub allow_lan: bool,
    /// Decrypt HTTPS. When off, CONNECT tunnels are relayed untouched.
    pub decrypt: bool,
    /// Hosts never decrypted (glob patterns), e.g. certificate-pinned apps.
    pub bypass: Vec<String>,
    /// Skip upstream certificate verification.
    pub insecure_upstream: bool,
    /// Per-body capture limit in bytes.
    pub body_cap: usize,
    pub max_sessions: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            port: 9090,
            allow_lan: false,
            decrypt: true,
            bypass: Vec::new(),
            insecure_upstream: false,
            body_cap: 16 * 1024 * 1024,
            max_sessions: 50_000,
        }
    }
}

pub fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}
