//! WebSocket relay with passive frame decoding (RFC 6455, RFC 7692).
//!
//! Bytes are forwarded as they arrive; the parser only observes a copy, so a
//! decoding problem can never corrupt the connection.

use base64::Engine as _;
use flate2::{Decompress, FlushDecompress, Status};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Bytes of one message kept for display.
const PREVIEW_CAP: usize = 256 * 1024;
/// Largest compressed message buffered for inflation.
const COMPRESSED_CAP: usize = 8 * 1024 * 1024;

pub struct Message {
    pub kind: &'static str,
    pub size: u64,
    pub data: String,
    pub truncated: bool,
}

enum Phase {
    Header,
    Payload {
        remaining: u64,
        mask: Option<[u8; 4]>,
        offset: usize,
        opcode: u8,
        fin: bool,
    },
}

pub struct Parser {
    phase: Phase,
    header: Vec<u8>,
    /// Opcode of the message being assembled (text or binary).
    msg_opcode: u8,
    msg: Vec<u8>,
    msg_size: u64,
    msg_compressed: bool,
    msg_overflow: bool,
    control: Vec<u8>,
    inflater: Option<Decompress>,
    reset_context: bool,
    broken: bool,
}

impl Parser {
    /// `deflate` enables permessage-deflate decoding; `reset_context` is set
    /// when this direction negotiated `*_no_context_takeover`.
    pub fn new(deflate: bool, reset_context: bool) -> Self {
        Self {
            phase: Phase::Header,
            header: Vec::with_capacity(14),
            msg_opcode: 0,
            msg: Vec::new(),
            msg_size: 0,
            msg_compressed: false,
            msg_overflow: false,
            control: Vec::new(),
            inflater: deflate.then(|| Decompress::new(false)),
            reset_context,
            broken: false,
        }
    }

    pub fn feed(&mut self, mut data: &[u8], emit: &mut impl FnMut(Message)) {
        while !data.is_empty() && !self.broken {
            match &mut self.phase {
                Phase::Header => {
                    let need = header_len(&self.header);
                    let take = (need - self.header.len()).min(data.len());
                    self.header.extend_from_slice(&data[..take]);
                    data = &data[take..];
                    if self.header.len() < header_len(&self.header) {
                        continue;
                    }
                    let h = std::mem::take(&mut self.header);
                    let fin = h[0] & 0x80 != 0;
                    let rsv1 = h[0] & 0x40 != 0;
                    let opcode = h[0] & 0x0f;
                    let masked = h[1] & 0x80 != 0;
                    let (len, mut at) = match h[1] & 0x7f {
                        126 => (u16::from_be_bytes([h[2], h[3]]) as u64, 4),
                        127 => (u64::from_be_bytes(h[2..10].try_into().unwrap()), 10),
                        n => (n as u64, 2),
                    };
                    let mask = masked.then(|| {
                        let m = [h[at], h[at + 1], h[at + 2], h[at + 3]];
                        at += 4;
                        m
                    });
                    let _ = at;
                    if opcode == 1 || opcode == 2 {
                        self.msg_opcode = opcode;
                        self.msg.clear();
                        self.msg_size = 0;
                        self.msg_overflow = false;
                        self.msg_compressed = rsv1 && self.inflater.is_some();
                    } else if opcode >= 8 {
                        self.control.clear();
                    } else if opcode != 0 {
                        // Reserved opcode: not a stream we understand.
                        self.broken = true;
                        return;
                    }
                    self.phase = Phase::Payload {
                        remaining: len,
                        mask,
                        offset: 0,
                        opcode,
                        fin,
                    };
                    if len == 0 {
                        self.end_frame(emit);
                    }
                }
                Phase::Payload {
                    remaining,
                    mask,
                    offset,
                    opcode,
                    ..
                } => {
                    let take = (*remaining).min(data.len() as u64) as usize;
                    let chunk = &data[..take];
                    data = &data[take..];
                    let control = *opcode >= 8;
                    let limit = if control {
                        125
                    } else if self.msg_compressed {
                        COMPRESSED_CAP
                    } else {
                        PREVIEW_CAP
                    };
                    let target = if control { &mut self.control } else { &mut self.msg };
                    let room = limit.saturating_sub(target.len()).min(take);
                    let start = target.len();
                    target.extend_from_slice(&chunk[..room]);
                    if let Some(m) = mask {
                        for (i, b) in target[start..].iter_mut().enumerate() {
                            *b ^= m[(*offset + i) & 3];
                        }
                    }
                    if !control {
                        self.msg_size += take as u64;
                        if room < take {
                            self.msg_overflow = true;
                        }
                    }
                    *offset += take;
                    *remaining -= take as u64;
                    if *remaining == 0 {
                        self.end_frame(emit);
                    }
                }
            }
        }
    }

    fn end_frame(&mut self, emit: &mut impl FnMut(Message)) {
        let Phase::Payload { opcode, fin, .. } = std::mem::replace(&mut self.phase, Phase::Header)
        else {
            return;
        };
        if opcode >= 8 {
            let (kind, data) = match opcode {
                8 => {
                    let text = if self.control.len() >= 2 {
                        let code = u16::from_be_bytes([self.control[0], self.control[1]]);
                        let reason = String::from_utf8_lossy(&self.control[2..]);
                        if reason.is_empty() { code.to_string() } else { format!("{code} {reason}") }
                    } else {
                        String::new()
                    };
                    ("close", text)
                }
                9 => ("ping", String::from_utf8_lossy(&self.control).into_owned()),
                _ => ("pong", String::from_utf8_lossy(&self.control).into_owned()),
            };
            emit(Message {
                kind,
                size: self.control.len() as u64,
                data,
                truncated: false,
            });
            return;
        }
        if !fin {
            return;
        }

        let mut truncated = self.msg_overflow;
        let mut payload = std::mem::take(&mut self.msg);
        if self.msg_compressed {
            // `None` means an earlier message already cost us the context.
            let result = match self.inflater.as_mut() {
                Some(inflater) if !self.msg_overflow => {
                    payload.extend_from_slice(&[0, 0, 0xff, 0xff]);
                    inflate(inflater, &payload, PREVIEW_CAP)
                }
                _ => None,
            };
            match result {
                Some((out, finished)) => {
                    payload = out;
                    truncated = !finished;
                    if self.reset_context {
                        if let Some(inflater) = self.inflater.as_mut() {
                            inflater.reset(false);
                        }
                    } else if !finished {
                        // The window is out of sync once a message is abandoned.
                        self.inflater = None;
                    }
                }
                None => {
                    self.inflater = None;
                    payload.clear();
                    truncated = true;
                }
            }
        }
        let text = self.msg_opcode == 1;
        let data = if text {
            String::from_utf8_lossy(&payload).into_owned()
        } else {
            let shown = &payload[..payload.len().min(64 * 1024)];
            if shown.len() < payload.len() {
                truncated = true;
            }
            base64::engine::general_purpose::STANDARD.encode(shown)
        };
        emit(Message {
            kind: if text { "text" } else { "binary" },
            size: self.msg_size,
            data,
            truncated,
        });
    }
}

fn header_len(h: &[u8]) -> usize {
    if h.len() < 2 {
        return 2;
    }
    let ext = match h[1] & 0x7f {
        126 => 2,
        127 => 8,
        _ => 0,
    };
    2 + ext + if h[1] & 0x80 != 0 { 4 } else { 0 }
}

/// Inflate a message, stopping once `cap` bytes of output exist so a
/// hostile peer cannot make the proxy expand gigabytes. Returns the output
/// and whether the whole message was consumed.
fn inflate(d: &mut Decompress, input: &[u8], cap: usize) -> Option<(Vec<u8>, bool)> {
    let mut out = Vec::new();
    let mut scratch = vec![0u8; 32 * 1024];
    let mut pos = 0usize;
    loop {
        let (in0, out0) = (d.total_in(), d.total_out());
        let status = d
            .decompress(&input[pos..], &mut scratch, FlushDecompress::Sync)
            .ok()?;
        let used = (d.total_in() - in0) as usize;
        let produced = (d.total_out() - out0) as usize;
        pos += used;
        let room = cap.saturating_sub(out.len()).min(produced);
        out.extend_from_slice(&scratch[..room]);
        if matches!(status, Status::StreamEnd) || (pos >= input.len() && produced < scratch.len()) {
            return Some((out, true));
        }
        if room < produced || out.len() >= cap {
            return Some((out, false));
        }
        if used == 0 && produced == 0 {
            return None;
        }
    }
}

/// Parsed `Sec-WebSocket-Extensions` response header.
#[derive(Clone, Copy, Default)]
pub struct Extensions {
    pub deflate: bool,
    pub client_no_context_takeover: bool,
    pub server_no_context_takeover: bool,
}

impl Extensions {
    pub fn parse(value: &str) -> Self {
        let v = value.to_ascii_lowercase();
        Self {
            deflate: v.contains("permessage-deflate"),
            client_no_context_takeover: v.contains("client_no_context_takeover"),
            server_no_context_takeover: v.contains("server_no_context_takeover"),
        }
    }
}

/// Copy bytes from `r` to `w`, reporting every chunk to `observe`.
pub async fn pump<R, W>(mut r: R, mut w: W, mut observe: impl FnMut(&[u8])) -> u64
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut buf = vec![0u8; 32 * 1024];
    let mut total = 0u64;
    loop {
        match r.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                observe(&buf[..n]);
                if w.write_all(&buf[..n]).await.is_err() {
                    break;
                }
                total += n as u64;
            }
        }
    }
    let _ = w.shutdown().await;
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(p: &mut Parser, bytes: &[u8]) -> Vec<(String, String)> {
        let mut out = Vec::new();
        // Feed one byte at a time to exercise every split point.
        for b in bytes {
            p.feed(std::slice::from_ref(b), &mut |m| out.push((m.kind.to_owned(), m.data)));
        }
        out
    }

    #[test]
    fn unmasked_text_and_fragments() {
        let mut p = Parser::new(false, false);
        let mut bytes = vec![0x81, 0x05];
        bytes.extend_from_slice(b"Hello");
        bytes.extend_from_slice(&[0x01, 0x03]);
        bytes.extend_from_slice(b"Hel");
        bytes.extend_from_slice(&[0x89, 0x00]); // ping between fragments
        bytes.extend_from_slice(&[0x80, 0x02]);
        bytes.extend_from_slice(b"lo");
        let got = collect(&mut p, &bytes);
        assert_eq!(
            got,
            vec![
                ("text".into(), "Hello".into()),
                ("ping".into(), "".into()),
                ("text".into(), "Hello".into())
            ]
        );
    }

    #[test]
    fn masked_text() {
        let mut p = Parser::new(false, false);
        let bytes = [0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58];
        assert_eq!(collect(&mut p, &bytes), vec![("text".into(), "Hello".into())]);
    }

    #[test]
    fn deflate_with_context_takeover() {
        // RFC 7692 §7.2.3.2: the same message twice, sharing the window.
        let mut p = Parser::new(true, false);
        let first = [0xc1, 0x07, 0xf2, 0x48, 0xcd, 0xc9, 0xc9, 0x07, 0x00];
        let second = [0xc1, 0x05, 0xf2, 0x00, 0x11, 0x00, 0x00];
        let mut bytes = first.to_vec();
        bytes.extend_from_slice(&second);
        assert_eq!(
            collect(&mut p, &bytes),
            vec![("text".into(), "Hello".into()), ("text".into(), "Hello".into())]
        );
    }

    #[test]
    fn bad_deflate_then_stray_continuation_does_not_panic() {
        let mut p = Parser::new(true, false);
        // A compressed text frame whose payload is not valid deflate...
        let mut bytes = vec![0xc1, 0x04, 0xff, 0xff, 0xff, 0xff];
        // ...followed by a continuation frame that belongs to no message.
        bytes.extend_from_slice(&[0x80, 0x01, b'x']);
        let got = collect(&mut p, &bytes);
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn inflation_stops_at_the_preview_cap() {
        use flate2::{Compress, Compression, FlushCompress};
        let plain = vec![b'a'; 8 * 1024 * 1024];
        let mut packed = Vec::with_capacity(64 * 1024);
        Compress::new(Compression::best(), false)
            .compress_vec(&plain, &mut packed, FlushCompress::Sync)
            .unwrap();
        let mut d = Decompress::new(false);
        let (out, finished) = inflate(&mut d, &packed, PREVIEW_CAP).unwrap();
        assert!(!finished);
        assert_eq!(out.len(), PREVIEW_CAP);
        assert!(d.total_out() < 2 * PREVIEW_CAP as u64, "stopped early, did not expand everything");
    }
}
