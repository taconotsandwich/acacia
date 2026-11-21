//! `Browser::navigate` returns once the new document has fired its load
//! event, so a test never reads a page that is still loading.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
    time::Duration,
};

use acacia_browser_test_support::{Browser, Launch, Missing, chrome_for_testing};
use serde_json::json;

const WATCHDOG: Duration = Duration::from_secs(30);

type HeldStylesheet = (String, Sender<()>);

#[test]
fn navigate_returns_after_the_load_event() {
    let chrome = match chrome_for_testing() {
        Ok(chrome) => chrome,
        Err(missing @ Missing::NotConfigured) => {
            println!("browser navigate: not run, {missing}");
            return;
        }
        Err(missing) => panic!("{missing}"),
    };
    let server = PageServer::start();
    let port = server.port;
    let mut browser = Browser::launch(&chrome, Launch::default());
    for page in ["first", "second"] {
        thread::scope(|scope| {
            let released = Arc::new(AtomicBool::new(false));
            let observed_release = Arc::clone(&released);
            let (returned, completed) = mpsc::channel();
            let browser = &mut browser;
            let navigation = scope.spawn(move || {
                browser.navigate(&format!("http://127.0.0.1:{port}/{page}"));
                let after_release = observed_release.load(Ordering::Acquire);
                let state = browser
                    .evaluate("[document.title, document.readyState, document.styleSheets.length]");
                returned.send((after_release, state)).unwrap();
            });
            let (stylesheet, release) = server.requested.recv_timeout(WATCHDOG).unwrap();
            assert_eq!(stylesheet, format!("{page}.css"));
            assert!(matches!(completed.try_recv(), Err(TryRecvError::Empty)));
            released.store(true, Ordering::Release);
            release.send(()).unwrap();
            let (after_release, state) = completed.recv_timeout(WATCHDOG).unwrap();
            assert!(
                after_release,
                "navigation returned before releasing {stylesheet}"
            );
            assert_eq!(state, json!([page, "complete", 1]));
            navigation.join().unwrap();
        });
    }
    drop(browser);
    drop(server);
}

struct PageServer {
    port: u16,
    requested: Receiver<HeldStylesheet>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl PageServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
        let port = listener.local_addr().expect("the bound address").port();
        let (requested, receiver) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let worker = thread::spawn(move || {
            let mut handlers = Vec::new();
            for stream in listener.incoming() {
                if stopped.load(Ordering::Acquire) {
                    break;
                }
                let requested = requested.clone();
                handlers.push(thread::spawn(move || respond(stream.unwrap(), &requested)));
            }
            for handler in handlers {
                handler.join().unwrap();
            }
        });
        Self {
            port,
            requested: receiver,
            stop,
            worker: Some(worker),
        }
    }
}

impl Drop for PageServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(worker) = self.worker.take() {
            worker.join().unwrap();
        }
    }
}

fn respond(mut stream: TcpStream, requested: &Sender<HeldStylesheet>) {
    stream.set_read_timeout(Some(WATCHDOG)).unwrap();
    let mut request = Vec::new();
    let mut buffer = [0; 1024];
    while !request.windows(4).any(|end| end == b"\r\n\r\n") {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(read) => request.extend_from_slice(&buffer[..read]),
        }
    }
    let request = String::from_utf8_lossy(&request);
    let name = request
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .trim_start_matches('/');
    let stylesheet = name.ends_with(".css");
    let (kind, body) = if stylesheet {
        let (release, released) = mpsc::channel();
        requested.send((name.to_owned(), release)).unwrap();
        released.recv_timeout(WATCHDOG).unwrap();
        ("text/css", String::new())
    } else {
        (
            "text/html",
            format!(
                "<!doctype html><title>{name}</title><link rel=\"stylesheet\" href=\"{name}.css\">"
            ),
        )
    };
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}
