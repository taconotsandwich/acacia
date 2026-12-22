//! Serves one Web bundle directory to the browsers of this computer.
//!
//! [`WebBundleServer`] answers on 127.0.0.1 only, one thread for each
//! connection, and sends the headers a page needs to be cross-origin isolated.
//! Its owner can answer requests ahead of the files, and take WebSocket
//! upgrades, through [`WebBundleRoutes`].

#![forbid(unsafe_code)]

mod files;
mod request;
mod response;
mod routes;
mod server;

pub use response::WebBundleResponse;
pub use routes::{ReplayStream, WebBundleRoutes};
pub use server::{WebBundleServer, WebBundleServerError, WebBundleServerOptions};
