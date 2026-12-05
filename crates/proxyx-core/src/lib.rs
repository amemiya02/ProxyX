//! ProxyX core: a high-performance intercepting HTTP/HTTPS proxy engine.
//!
//! The crate has no GUI dependencies; the desktop app and the headless CLI
//! are thin shells around [`Engine`].

pub mod ca;
pub mod capture;
pub mod export;
pub mod model;
pub mod proxy;
pub mod rules;
pub mod store;
pub mod system;
pub mod upstream;
pub mod util;
pub mod view;
pub mod ws;

pub use model::{Detail, Event, Session, Settings, State, Summary};
pub use proxy::{Engine, SendSpec};
pub use rules::{Action, Rule};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("certificate error: {0}")]
    Cert(String),
    #[error("TLS setup failed: {0}")]
    Tls(String),
    #[error("could not listen on port {0}: {1}")]
    Bind(u16, String),
    #[error("session not found")]
    NotFound,
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    System(String),
}
