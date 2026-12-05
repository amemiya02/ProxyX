//! Turning captured bytes into something a UI can show: content decoding,
//! charset handling and text/image/binary classification.

use std::io::Read;

use base64::Engine as _;
use serde::Serialize;

use crate::model::{Body, Headers, Session};

/// Upper bound on decompressed output, against decompression bombs.
const DECODE_LIMIT: u64 = 64 * 1024 * 1024;
/// Text sent to the UI in one piece.
const TEXT_LIMIT: usize = 4 * 1024 * 1024;
const IMAGE_LIMIT: usize = 16 * 1024 * 1024;
const BINARY_PREVIEW: usize = 64 * 1024;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BodyView {
    /// "empty", "text", "image" or "binary".
    pub kind: &'static str,
    pub mime: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base64: Option<String>,
    /// Bytes on the wire.
    pub size: u64,
    /// Bytes after content decoding.
    pub decoded_size: u64,
    /// The capture limit cut the body short.
    pub truncated: bool,
    /// Only the first part is included in this view.
    pub clipped: bool,
    pub encoding: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Undo `Content-Encoding`. Unknown codings are returned unchanged.
pub fn decode(data: &[u8], encoding: &str) -> Result<Vec<u8>, String> {
    let mut out = data.to_vec();
    // Codings are listed in the order applied; undo them in reverse.
    for coding in encoding.split(',').map(|s| s.trim().to_ascii_lowercase()).rev() {
        out = match coding.as_str() {
            "" | "identity" => out,
            "gzip" | "x-gzip" => read_all(flate2::read::MultiGzDecoder::new(&out[..]))?,
            "deflate" => read_all(flate2::read::ZlibDecoder::new(&out[..]))
                .or_else(|_| read_all(flate2::read::DeflateDecoder::new(&out[..])))?,
            "br" => read_all(brotli::Decompressor::new(&out[..], 8192))?,
            "zstd" => read_all(zstd::stream::read::Decoder::new(&out[..]).map_err(|e| e.to_string())?)?,
            other => return Err(format!("unsupported content encoding: {other}")),
        };
    }
    Ok(out)
}

fn read_all(r: impl Read) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    r.take(DECODE_LIMIT).read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

fn charset(content_type: &str) -> Option<&'static encoding_rs::Encoding> {
    let lower = content_type.to_ascii_lowercase();
    let label = lower.split("charset=").nth(1)?;
    let label = label.split(';').next()?.trim().trim_matches('"');
    encoding_rs::Encoding::for_label(label.as_bytes())
}

fn is_text_mime(mime: &str) -> bool {
    mime.starts_with("text/")
        || mime.ends_with("+json")
        || mime.ends_with("+xml")
        || matches!(
            mime,
            "application/json"
                | "application/javascript"
                | "application/x-javascript"
                | "application/ecmascript"
                | "application/xml"
                | "application/x-www-form-urlencoded"
                | "application/graphql"
                | "application/x-ndjson"
                | "application/manifest+json"
                | "application/x-mpegurl"
                | "application/vnd.apple.mpegurl"
                | "image/svg+xml"
        )
}

fn sniff_image(data: &[u8]) -> Option<&'static str> {
    match data {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', ..] => Some("image/avif"),
        [0, 0, 1, 0, ..] => Some("image/x-icon"),
        _ => None,
    }
}

/// Decoded bytes of a body, falling back to the raw bytes when decoding
/// fails (for example because the capture was truncated). The note is a
/// `@code|reason` message for the interface to translate.
pub fn decoded(body: &Body, headers: &Headers) -> (Vec<u8>, Option<String>) {
    let encoding = Session::header(headers, "content-encoding").unwrap_or("");
    match decode(&body.data, encoding) {
        Ok(d) => (d, None),
        Err(e) if body.truncated => {
            (body.data.to_vec(), Some(format!("@rawBytesCut|{e}")))
        }
        Err(e) => (body.data.to_vec(), Some(format!("@rawBytes|{e}"))),
    }
}

pub fn body_view(body: &Body, headers: &Headers) -> BodyView {
    let content_type = Session::header(headers, "content-type").unwrap_or("");
    let mut mime = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let encoding = Session::header(headers, "content-encoding").unwrap_or("").to_owned();
    let mut view = BodyView {
        kind: "empty",
        mime: mime.clone(),
        text: None,
        base64: None,
        size: body.size,
        decoded_size: 0,
        truncated: body.truncated,
        clipped: false,
        encoding,
        note: None,
    };
    if body.data.is_empty() {
        return view;
    }
    let (data, note) = decoded(body, headers);
    view.note = note;
    view.decoded_size = data.len() as u64;

    let image = if mime.starts_with("image/") && mime != "image/svg+xml" {
        Some(mime.clone())
    } else {
        sniff_image(&data).map(str::to_owned)
    };
    if let Some(image_mime) = image
        && data.len() <= IMAGE_LIMIT {
            mime = image_mime;
            view.kind = "image";
            view.mime = mime;
            view.base64 = Some(base64::engine::general_purpose::STANDARD.encode(&data));
            return view;
        }

    if is_text_mime(&mime) || utf8_prefix_ok(&data) {
        let shown = &data[..data.len().min(TEXT_LIMIT)];
        view.clipped = shown.len() < data.len();
        let text = match charset(content_type) {
            Some(enc) if enc != encoding_rs::UTF_8 => enc.decode(shown).0.into_owned(),
            _ => String::from_utf8_lossy(shown).into_owned(),
        };
        view.kind = "text";
        view.text = Some(text);
        return view;
    }

    let shown = &data[..data.len().min(BINARY_PREVIEW)];
    view.clipped = shown.len() < data.len();
    view.kind = "binary";
    view.base64 = Some(base64::engine::general_purpose::STANDARD.encode(shown));
    view
}

/// True when the first few KB are valid UTF-8 apart from a multi-byte
/// sequence split at the cut.
fn utf8_prefix_ok(data: &[u8]) -> bool {
    if data.contains(&0) {
        return false;
    }
    let head = &data[..data.len().min(4096)];
    match std::str::from_utf8(head) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none() && e.valid_up_to() > 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn gzip_roundtrip() {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(b"{\"ok\":true}").unwrap();
        let gz = enc.finish().unwrap();
        assert_eq!(decode(&gz, "gzip").unwrap(), b"{\"ok\":true}");
        assert!(decode(b"nope", "gzip").is_err());
    }

    #[test]
    fn classify() {
        let headers = vec![("content-type".to_owned(), "application/json".to_owned())];
        let body = Body {
            data: bytes::Bytes::from_static(b"{}"),
            size: 2,
            truncated: false,
        };
        assert_eq!(body_view(&body, &headers).kind, "text");
        let png = Body {
            data: bytes::Bytes::from_static(&[0x89, b'P', b'N', b'G', 0, 0]),
            size: 6,
            truncated: false,
        };
        assert_eq!(body_view(&png, &Vec::new()).kind, "image");
        let bin = Body {
            data: bytes::Bytes::from_static(&[0, 1, 2, 3]),
            size: 4,
            truncated: false,
        };
        assert_eq!(body_view(&bin, &Vec::new()).kind, "binary");
    }
}
