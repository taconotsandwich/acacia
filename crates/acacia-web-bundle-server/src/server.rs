use std::{
    collections::HashMap,
    io,
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread::{self, JoinHandle},
    time::Duration,
};

use crate::{
    files::BundleFiles,
    request::{RequestHead, asks_for_head},
    response::WebBundleResponse,
    routes::{ReplayStream, WebBundleRoutes},
};

const CONNECTION_TIMEOUT: Duration = Duration::from_secs(5);
/// Keeps the accept loop from spinning while the process has no descriptor
/// left for another connection.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(10);

/// How a [`WebBundleServer`] serves its directory.
#[derive(Clone, Default)]
pub struct WebBundleServerOptions {
    /// The port to bind; 0 picks a free one.
    pub port: u16,
    /// HTML added to the end of the root `index.html` as it is served.
    pub index_suffix: String,
    /// What answers ahead of the files.
    pub routes: Option<Arc<dyn WebBundleRoutes>>,
}

/// Why a [`WebBundleServer`] did not start.
#[derive(Debug, thiserror::Error)]
pub enum WebBundleServerError {
    #[error("Web bundle root {} is not a directory", .path.display())]
    RootNotDirectory { path: PathBuf },

    #[error("failed to bind the Web development server on port {port}: {source}")]
    Bind {
        port: u16,
        #[source]
        source: io::Error,
    },

    #[error("failed to spawn the Web development server thread: {source}")]
    ThreadSpawn {
        #[source]
        source: io::Error,
    },
}

/// Serves one directory on 127.0.0.1 from its own threads, until it is stopped
/// or dropped.
pub struct WebBundleServer {
    address: SocketAddr,
    site: Arc<Site>,
    accepting: Option<JoinHandle<()>>,
}

impl WebBundleServer {
    /// Starts to serve the files under `root`.
    pub fn start(root: &Path, options: WebBundleServerOptions) -> Result<Self, WebBundleServerError> {
        let WebBundleServerOptions {
            port,
            index_suffix,
            routes,
        } = options;
        let root = root.canonicalize().ok().filter(|root| root.is_dir()).ok_or_else(|| {
            WebBundleServerError::RootNotDirectory {
                path: root.to_path_buf(),
            }
        })?;
        let bind_error = |source| WebBundleServerError::Bind { port, source };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(bind_error)?;
        let address = listener.local_addr().map_err(bind_error)?;
        let site = Arc::new(Site {
            files: BundleFiles { root, index_suffix },
            routes,
            connections: Mutex::default(),
        });
        let accepting = thread::Builder::new()
            .name("acacia-web-bundle-server".to_owned())
            .spawn({
                let site = Arc::clone(&site);
                move || site.accept(&listener)
            })
            .map_err(|source| WebBundleServerError::ThreadSpawn { source })?;
        Ok(Self {
            address,
            site,
            accepting: Some(accepting),
        })
    }

    /// The loopback address the server is bound to.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// The URL of the root, `http://127.0.0.1:<port>/`.
    pub fn url(&self) -> String {
        format!("http://{}/", self.address)
    }

    /// Closes every open connection, even in the middle of a request, and
    /// returns once no thread of the server is left. Stopping again does
    /// nothing.
    pub fn stop(&mut self) {
        let Some(accepting) = self.accepting.take() else {
            return;
        };
        self.site.connections().close_all();
        // The accept loop looks again only when a connection arrives. A refused
        // one means that another has already ended it.
        let _ = TcpStream::connect(self.address);
        // It panics when a route did, and that connection has already failed.
        let _ = accepting.join();
    }
}

impl Drop for WebBundleServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What the threads of a server share.
struct Site {
    files: BundleFiles,
    routes: Option<Arc<dyn WebBundleRoutes>>,
    connections: Mutex<Connections>,
}

impl Site {
    fn connections(&self) -> MutexGuard<'_, Connections> {
        self.connections.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Serves each connection on a thread of its own until the server stops,
    /// then waits for those threads.
    fn accept(&self, listener: &TcpListener) {
        thread::scope(|scope| {
            loop {
                let accepted = listener.accept().and_then(|(stream, _)| {
                    let Some(open) = self.open(&stream)? else {
                        return Ok(false);
                    };
                    thread::Builder::new()
                        .name("acacia-web-bundle-connection".to_owned())
                        .spawn_scoped(scope, move || {
                            if let Err(error) = self.serve(stream, open) {
                                eprintln!("Web development server request failed: {error}");
                            }
                        })?;
                    Ok(true)
                });
                match accepted {
                    Ok(true) => {}
                    Ok(false) => return,
                    Err(error) => {
                        eprintln!("Web development server could not accept a connection: {error}");
                        thread::sleep(ACCEPT_RETRY_DELAY);
                    }
                }
            }
        });
    }

    /// Keeps a connection to close when the server stops, or gives `None` once
    /// it has.
    fn open(&self, stream: &TcpStream) -> io::Result<Option<OpenConnection<'_>>> {
        let mut connections = self.connections();
        if connections.stopped {
            return Ok(None);
        }
        let id = connections.next_id;
        connections.streams.insert(id, stream.try_clone()?);
        connections.next_id += 1;
        Ok(Some(OpenConnection { site: self, id }))
    }

    /// Reads the request of a connection, then answers it or hands the
    /// connection to the routes.
    fn serve(&self, stream: TcpStream, open: OpenConnection<'_>) -> io::Result<()> {
        stream.set_read_timeout(Some(CONNECTION_TIMEOUT))?;
        stream.set_write_timeout(Some(CONNECTION_TIMEOUT))?;
        let mut received = Vec::new();
        let head = match RequestHead::read(&stream, &mut received) {
            Ok(Some(head)) => head,
            Ok(None) => return Ok(()),
            Err(error) => return error.answer(&stream, &received),
        };
        if head.asks_for_websocket
            && let Some(routes) = &self.routes
        {
            // The connection is the routes' to close from the moment they get
            // it, and the server's again only if they refuse it.
            drop(open);
            let Err(refused) = Arc::clone(routes).upgrade(&head.path, ReplayStream::new(received, stream)) else {
                return Ok(());
            };
            let (received, stream) = refused.into_parts();
            return match self.open(&stream)? {
                Some(_open) => self.answer(&head, &received, &stream),
                None => Ok(()),
            };
        }
        self.answer(&head, &received, &stream)
    }

    /// Reads the rest of a request and answers it.
    fn answer(&self, head: &RequestHead, received: &[u8], stream: &TcpStream) -> io::Result<()> {
        match head.read_body(received, stream) {
            Ok(body) => self.respond(head, &body).send(stream, asks_for_head(received)),
            Err(error) => error.answer(stream, received),
        }
    }

    fn respond(&self, head: &RequestHead, body: &[u8]) -> WebBundleResponse {
        let answer = self
            .routes
            .as_ref()
            .and_then(|routes| routes.answer(&head.method, &head.path, body));
        match answer {
            Some(response) => response,
            None if matches!(head.method.as_str(), "GET" | "HEAD") => self.files.respond(&head.path),
            None => WebBundleResponse::error(405),
        }
    }
}

/// A connection the server closes when it stops, for as long as this lives.
struct OpenConnection<'a> {
    site: &'a Site,
    id: u64,
}

impl Drop for OpenConnection<'_> {
    fn drop(&mut self) {
        self.site.connections().streams.remove(&self.id);
    }
}

/// Another handle to the socket of each connection the server still owns.
#[derive(Default)]
struct Connections {
    stopped: bool,
    next_id: u64,
    streams: HashMap<u64, TcpStream>,
}

impl Connections {
    fn close_all(&mut self) {
        self.stopped = true;
        for (_, stream) in self.streams.drain() {
            // A connection that its client has reset is closed already.
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}
