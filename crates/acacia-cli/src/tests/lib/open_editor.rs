//! A stand-in for the editor that has a project open, for what this process asks
//! of it.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixListener,
    path::Path,
    sync::{Mutex, mpsc},
};

use acacia_editor_protocol::{
    EditorHostResponse, EditorHostValue,
    editor_lock::{EditorEndpoint, EditorPresence, HostMode},
    encode_response,
    routes::api,
};
use serde_json::{Value, json};

/// The session of the editor.
pub(crate) const SESSION: &str = "0d8f5f2e-6c1b-4f0a-9a55-3f4a1c2b7e90";

pub(crate) fn project() -> tempfile::TempDir {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
    tempfile::tempdir().unwrap()
}

/// An editor of `project`, on a thread, that answers each request but the
/// question which session it is with what `answer` makes of it. A `None` closes
/// the editor. Answers what `body` does, and the requests.
pub(crate) fn with_editor<T>(
    project: &Path,
    mut answer: impl FnMut(&Value) -> Option<EditorHostResponse> + Send,
    body: impl FnOnce() -> T,
) -> (T, Vec<Value>) {
    let presence = EditorPresence::open(project, HostMode::Live).unwrap();
    let socket = project.join("editor.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    presence
        .answer_on(Some(EditorEndpoint {
            session: SESSION.into(),
            socket: socket.clone(),
        }))
        .unwrap();
    let requests = Mutex::new(Vec::new());
    let status = json!({"result":{"value":{"session":SESSION,"mode":"live","project":project}}});
    let (closing, closed) = mpsc::channel::<()>();
    let done = std::thread::scope(|scope| {
        let requests = &requests;
        scope.spawn(move || {
            let _presence = presence;
            for connection in listener.incoming() {
                if closed.try_recv() != Err(mpsc::TryRecvError::Empty) {
                    return;
                }
                let mut connection = BufReader::new(connection.unwrap());
                let mut line = String::new();
                while connection.read_line(&mut line).unwrap() > 0 {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    line.clear();
                    let reply = if request["arguments"]["operation"] == api::EDITOR_SESSION_STATUS {
                        value(status.clone())
                    } else {
                        let reply = answer(&request);
                        requests.lock().unwrap().push(request);
                        match reply {
                            Some(reply) => reply,
                            None => return,
                        }
                    };
                    let reply = format!("{}\n", encode_response(&reply).unwrap());
                    connection.get_mut().write_all(reply.as_bytes()).unwrap();
                }
            }
        });
        let done = body();
        drop(closing);
        let _ = std::os::unix::net::UnixStream::connect(&socket);
        done
    });
    std::fs::remove_file(&socket).unwrap();
    (done, requests.into_inner().unwrap())
}

pub(crate) fn value(value: Value) -> EditorHostResponse {
    EditorHostResponse::success(Some(EditorHostValue::from_json(value)))
}
