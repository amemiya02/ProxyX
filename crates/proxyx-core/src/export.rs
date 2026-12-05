//! Export: HAR 1.2 archives and cURL commands.

use base64::Engine as _;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::model::{Headers, Session};
use crate::view;

fn header_list(headers: &Headers) -> Vec<Value> {
    headers
        .iter()
        .map(|(k, v)| json!({ "name": k, "value": v }))
        .collect()
}

fn query_list(url: &str) -> Vec<Value> {
    let Some((_, q)) = url.split_once('?') else {
        return Vec::new();
    };
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            json!({ "name": k, "value": v })
        })
        .collect()
}

fn har_version(v: &str) -> &str {
    if v.is_empty() { "HTTP/1.1" } else { v }
}

fn entry(s: &Session) -> Value {
    let started = OffsetDateTime::from_unix_timestamp_nanos((s.summary.ts * 1_000_000.0) as i128)
        .ok()
        .and_then(|t| t.format(&Rfc3339).ok())
        .unwrap_or_default();

    let mut request = json!({
        "method": s.summary.method,
        "url": s.url,
        "httpVersion": har_version(&s.req_version),
        "cookies": [],
        "headers": header_list(&s.req_headers),
        "queryString": query_list(&s.url),
        "headersSize": -1,
        "bodySize": s.req_body.size,
    });
    if !s.req_body.data.is_empty() {
        let (data, _) = view::decoded(&s.req_body, &s.req_headers);
        let mime = Session::header(&s.req_headers, "content-type").unwrap_or("application/octet-stream");
        request["postData"] = match String::from_utf8(data) {
            Ok(text) => json!({ "mimeType": mime, "text": text }),
            Err(e) => json!({
                "mimeType": mime,
                "text": base64::engine::general_purpose::STANDARD.encode(e.as_bytes()),
                "encoding": "base64",
            }),
        };
    }

    let (data, _) = view::decoded(&s.res_body, &s.res_headers);
    let mut content = json!({
        "size": data.len(),
        "mimeType": Session::header(&s.res_headers, "content-type").unwrap_or(""),
    });
    if !data.is_empty() {
        match String::from_utf8(data) {
            Ok(text) => content["text"] = json!(text),
            Err(e) => {
                content["text"] = json!(base64::engine::general_purpose::STANDARD.encode(e.as_bytes()));
                content["encoding"] = json!("base64");
            }
        }
    }

    let t = &s.timing;
    let phase = |v: Option<f64>| v.unwrap_or(-1.0);
    let setup = t.dns.unwrap_or(0.0) + t.connect.unwrap_or(0.0) + t.tls.unwrap_or(0.0);
    let mut out = json!({
        "startedDateTime": started,
        "time": s.summary.duration.max(0.0),
        "request": request,
        "response": {
            "status": s.summary.status,
            "statusText": http::StatusCode::from_u16(s.summary.status)
                .ok()
                .and_then(|c| c.canonical_reason())
                .unwrap_or(""),
            "httpVersion": har_version(&s.res_version),
            "cookies": [],
            "headers": header_list(&s.res_headers),
            "content": content,
            "redirectURL": Session::header(&s.res_headers, "location").unwrap_or(""),
            "headersSize": -1,
            "bodySize": s.res_body.size,
        },
        "cache": {},
        "timings": {
            "blocked": -1,
            "dns": phase(t.dns),
            "connect": t.connect.map(|c| c + t.tls.unwrap_or(0.0)).unwrap_or(-1.0),
            "ssl": phase(t.tls),
            "send": 0,
            "wait": t.wait.map(|w| (w - setup).max(0.0)).unwrap_or(0.0),
            "receive": t.receive.unwrap_or(0.0),
        },
    });
    if let Some(addr) = &s.remote_addr {
        let ip = addr.rsplit_once(':').map(|(ip, _)| ip).unwrap_or(addr);
        out["serverIPAddress"] = json!(ip.trim_start_matches('[').trim_end_matches(']'));
    }
    if let Some(e) = &s.summary.error {
        out["comment"] = json!(e);
    }
    out
}

/// Build a HAR document from sessions; tunnels carry no HTTP and are skipped.
pub fn har<'a>(sessions: impl Iterator<Item = &'a Session>) -> Value {
    let entries: Vec<Value> = sessions
        .filter(|s| s.summary.method != "CONNECT")
        .map(entry)
        .collect();
    json!({
        "log": {
            "version": "1.2",
            "creator": { "name": "ProxyX", "version": env!("CARGO_PKG_VERSION") },
            "entries": entries,
        }
    })
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// A cURL command reproducing the request.
pub fn curl(s: &Session) -> String {
    let mut parts = vec![format!("curl {}", sh_quote(&s.url))];
    if s.summary.method != "GET" {
        parts.push(format!("-X {}", s.summary.method));
    }
    let mut compressed = false;
    for (k, v) in &s.req_headers {
        let lower = k.to_ascii_lowercase();
        if matches!(lower.as_str(), "content-length" | "host" | "connection" | "proxy-connection")
            || lower.starts_with(':')
        {
            continue;
        }
        if lower == "accept-encoding" {
            compressed = true;
            continue;
        }
        parts.push(format!("-H {}", sh_quote(&format!("{k}: {v}"))));
    }
    if !s.req_body.data.is_empty() {
        let (data, _) = view::decoded(&s.req_body, &s.req_headers);
        match String::from_utf8(data) {
            Ok(text) => parts.push(format!("--data-raw {}", sh_quote(&text))),
            Err(_) => parts.push("--data-binary @request-body.bin".into()),
        }
    }
    if compressed {
        parts.push("--compressed".into());
    }
    parts.join(" \\\n  ")
}
