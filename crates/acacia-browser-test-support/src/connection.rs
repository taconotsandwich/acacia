use serde_json::{Value, json};
use std::{
    collections::HashSet,
    net::TcpStream,
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket};

pub(super) struct Connection {
    socket: WebSocket<TcpStream>,
    next: u64,
    pub session: Option<String>,
    pub loaded: HashSet<String>,
    pub console: Vec<String>,
    pub errors: Vec<String>,
    pub protocol: Vec<String>,
}

impl Connection {
    pub fn open(port: u16, path: &str, timeout: Duration) -> Result<Self, String> {
        let stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), timeout)
            .map_err(|error| error.to_string())?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|error| error.to_string())?;
        stream
            .set_write_timeout(Some(timeout))
            .map_err(|error| error.to_string())?;
        let (socket, _) = tungstenite::client(format!("ws://127.0.0.1:{port}{path}"), stream)
            .map_err(|error| error.to_string())?;
        Ok(Self {
            socket,
            next: 0,
            session: None,
            loaded: HashSet::new(),
            console: Vec::new(),
            errors: Vec::new(),
            protocol: Vec::new(),
        })
    }

    pub fn command(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        self.next += 1;
        let id = self.next;
        let mut request = json!({"id": id, "method": method, "params": params});
        if !method.starts_with("Browser.") && !method.starts_with("Target.") {
            request["sessionId"] = self.session.clone().map_or(Value::Null, Value::String);
        }
        self.socket
            .get_mut()
            .set_write_timeout(Some(timeout))
            .map_err(|error| error.to_string())?;
        self.socket
            .send(Message::Text(request.to_string().into()))
            .map_err(|error| error.to_string())?;
        let deadline = Instant::now() + timeout;
        loop {
            let message = self.receive(deadline)?;
            if message.get("id").and_then(Value::as_u64) == Some(id) {
                return match message.get("error") {
                    Some(error) => Err(format!("{method}: {error}")),
                    None => Ok(message["result"].clone()),
                };
            }
        }
    }

    pub fn wait_loaded(&mut self, loader: &str, timeout: Duration) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        while !self.loaded.remove(loader) {
            self.receive(deadline)?;
        }
        Ok(())
    }

    fn receive(&mut self, deadline: Instant) -> Result<Value, String> {
        loop {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .ok_or("CDP request timed out")?;
            self.socket
                .get_mut()
                .set_read_timeout(Some(remaining))
                .map_err(|error| error.to_string())?;
            let message = self.socket.read().map_err(|error| error.to_string())?;
            let Message::Text(text) = message else {
                if matches!(message, Message::Close(_)) {
                    return Err("browser connection closed".into());
                }
                continue;
            };
            let value: Value = serde_json::from_str(text.as_ref()).map_err(|error| {
                let error = format!("invalid CDP message: {error}: {text}");
                self.protocol.push(error.clone());
                error
            })?;
            let params = &value["params"];
            match value["method"].as_str() {
                Some("Runtime.consoleAPICalled") => {
                    let args = params["args"]
                        .as_array()
                        .map(|args| args.iter().map(remote_text).collect::<Vec<_>>().join(" "))
                        .unwrap_or_default();
                    self.console.push(format!(
                        "{}: {args}",
                        params["type"].as_str().unwrap_or("unknown")
                    ));
                }
                Some("Runtime.exceptionThrown") => self
                    .errors
                    .push(exception_text(&params["exceptionDetails"])),
                Some("Page.lifecycleEvent") if params["name"] == "load" => {
                    if let Some(loader) = params["loaderId"].as_str() {
                        self.loaded.insert(loader.to_owned());
                    }
                }
                _ => {}
            }
            return Ok(value);
        }
    }
}

pub(super) fn exception_text(details: &Value) -> String {
    let text = details["text"].as_str().unwrap_or_default();
    match details.get("exception") {
        Some(exception) => format!("{text} {}", remote_text(exception)),
        None => text.to_owned(),
    }
}

fn remote_text(object: &Value) -> String {
    if let Some(text) = object["value"].as_str() {
        return text.to_owned();
    }
    if let Some(description) = object["description"].as_str() {
        return description.to_owned();
    }
    object.get("value").map_or_else(
        || object["type"].as_str().unwrap_or("undefined").to_owned(),
        Value::to_string,
    )
}
