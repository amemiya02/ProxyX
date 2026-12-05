//! A body wrapper that forwards frames untouched while keeping a bounded copy.
//!
//! Nothing is buffered ahead of the consumer, so the proxy adds no latency to
//! streaming responses; the copy is reference-counted `Bytes`, not a memcpy,
//! until the frames are stitched together at the end.

use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::{Bytes, BytesMut};
use http_body::{Body, Frame, SizeHint};
use pin_project_lite::pin_project;

pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, Default)]
pub struct Captured {
    pub data: Bytes,
    pub size: u64,
    pub truncated: bool,
    /// `false` when the stream was dropped or failed before its end.
    pub complete: bool,
    pub error: Option<String>,
}

type Done = Box<dyn FnOnce(Captured) + Send + Sync>;

pin_project! {
    pub struct CaptureBody<B> {
        #[pin]
        inner: B,
        chunks: Vec<Bytes>,
        kept: usize,
        size: u64,
        cap: usize,
        done: Option<Done>,
    }

    impl<B> PinnedDrop for CaptureBody<B> {
        fn drop(this: Pin<&mut Self>) {
            let this = this.project();
            finish(this.chunks, *this.kept, *this.size, this.done, false, None);
        }
    }
}

impl<B> CaptureBody<B> {
    pub fn new(inner: B, cap: usize, done: impl FnOnce(Captured) + Send + Sync + 'static) -> Self {
        Self {
            inner,
            chunks: Vec::new(),
            kept: 0,
            size: 0,
            cap,
            done: Some(Box::new(done)),
        }
    }
}

fn finish(
    chunks: &mut Vec<Bytes>,
    kept: usize,
    size: u64,
    done: &mut Option<Done>,
    complete: bool,
    error: Option<String>,
) {
    let Some(done) = done.take() else { return };
    let data = match chunks.len() {
        0 => Bytes::new(),
        1 => chunks.pop().unwrap(),
        _ => {
            let mut buf = BytesMut::with_capacity(kept);
            for c in chunks.drain(..) {
                buf.extend_from_slice(&c);
            }
            buf.freeze()
        }
    };
    done(Captured {
        data,
        size,
        truncated: size > kept as u64,
        complete,
        error,
    });
}

impl<B> Body for CaptureBody<B>
where
    B: Body<Data = Bytes>,
    B::Error: Into<BoxError>,
{
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        let mut this = self.project();
        match std::task::ready!(this.inner.as_mut().poll_frame(cx)) {
            Some(Ok(frame)) => {
                if let Some(data) = frame.data_ref() {
                    *this.size += data.len() as u64;
                    let room = this.cap.saturating_sub(*this.kept);
                    if room > 0 {
                        let take = room.min(data.len());
                        this.chunks.push(data.slice(..take));
                        *this.kept += take;
                    }
                }
                if this.inner.is_end_stream() {
                    finish(this.chunks, *this.kept, *this.size, this.done, true, None);
                }
                Poll::Ready(Some(Ok(frame)))
            }
            Some(Err(e)) => {
                let e: BoxError = e.into();
                finish(this.chunks, *this.kept, *this.size, this.done, false, Some(e.to_string()));
                Poll::Ready(Some(Err(e)))
            }
            None => {
                finish(this.chunks, *this.kept, *this.size, this.done, true, None);
                Poll::Ready(None)
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}
