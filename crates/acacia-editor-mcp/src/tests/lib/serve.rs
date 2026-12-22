//! What [`serve`] refuses before it serves anyone.

use super::*;
use crate::{DEFAULT_HTTP_ADDRESS, HttpOptions, HttpTransportError, McpServerError, Transport, serve};

#[test]
fn an_off_loopback_address_without_tls_is_refused_first() {
    let mut http = HttpOptions {
        address: DEFAULT_HTTP_ADDRESS,
        tls: None,
        allow_plain: false,
        token: None,
        read_only_token: None,
    };
    http.address.set_ip([192, 0, 2, 1].into());
    let expected = http.address;
    let error = serve(editor::missing(), Transport::Http(http)).err().unwrap();
    assert!(
        matches!(
            error,
            McpServerError::Http(HttpTransportError::PlainOffLoopback { address }) if address == expected
        ),
        "{error}"
    );
}

/// The agent hears the protocol on the pipes it was given and nothing else, and
/// hanging up ends the server.
#[test]
fn a_stdio_server_answers_on_its_pipes_until_the_client_hangs_up() {
    let (input, mut to_server) = std::io::pipe().unwrap();
    let (from_server, output) = std::io::pipe().unwrap();
    let server = std::thread::spawn(move || {
        let pipes = Transport::Stdio {
            input: std::fs::File::from(std::os::fd::OwnedFd::from(input)),
            output: std::fs::File::from(std::os::fd::OwnedFd::from(output)),
        };
        serve(editor::missing(), pipes).map_err(|error| error.to_string())
    });
    let initialize = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "pipes", "version": "0" }
        }
    });
    writeln!(to_server, "{initialize}").unwrap();
    let mut lines = BufReader::new(from_server).lines();
    let answer: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
    assert_eq!(answer["result"]["serverInfo"]["name"], "acacia-editor-mcp", "{answer}");
    let initialized = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    writeln!(to_server, "{initialized}").unwrap();
    drop(to_server);
    server.join().unwrap().unwrap();
    assert!(lines.next().is_none());
}
