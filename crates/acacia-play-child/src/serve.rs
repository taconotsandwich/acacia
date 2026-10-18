//! The `PlayModeBackend` service loop behind the IPC protocol.
//!
//! One call in is one line out, in order, flushed per answer: the host may block
//! on the answer to the call it just wrote. A one-way message -- an envelope
//! without an id -- is acted on and never answered; what it is refused travels
//! as a warning in the logs of the next answer that carries logs. The loop is
//! deliberately hard to kill from the outside -- a line that is not a request is
//! answered as such and the loop continues, so a host that garbles one frame does
//! not lose the live world behind it. Only end of input or an explicit
//! [`Request::Shutdown`](acacia_editor_play::ipc::Request::Shutdown) stops it.

use std::io::{self, BufRead, Write};

use acacia_editor_play::ipc::{self, Request, RequestEnvelope, Response, ResponseEnvelope};
use acacia_editor_play::{PlayLog, PlayLogLevel, PlayModeBackend};

use crate::protocol;

/// Serve `backend` over one pair of framed streams until the input ends or a
/// shutdown is requested.
///
/// The only errors reported are transport errors: a request that the backend
/// refuses, and a frame that is not a request at all, are both answered on the
/// wire.
pub fn run(
    mut reader: impl BufRead,
    mut writer: impl Write,
    backend: &mut dyn PlayModeBackend,
) -> io::Result<()> {
    let mut line = Vec::new();
    let mut refused = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        // Bytes, not a `String`: a host that writes something that is not even
        // text must get an answer like any other unreadable frame, rather than
        // ending the session on a decoding error the loop never sees.
        let text = String::from_utf8_lossy(&line);

        let (answer, stop) = match ipc::decode::<RequestEnvelope>(&text) {
            Ok(envelope) => {
                let stop = matches!(envelope.request, Request::Shutdown);
                let mut response = protocol::handle(envelope.request, backend);
                let Some(id) = envelope.id else {
                    if let Response::Ack(Err(error)) = response {
                        refused.push(PlayLog::new(PlayLogLevel::Warn, error.to_string(), "input"));
                    }
                    if stop {
                        return Ok(());
                    }
                    continue;
                };
                if let Response::Step(Ok(result)) = &mut response {
                    result.logs.splice(0..0, refused.drain(..));
                }
                (ResponseEnvelope::to(id, response), stop)
            }
            Err(error) => (ResponseEnvelope::invalid(error.to_string()), false),
        };

        write_frame(&mut writer, &answer)?;
        if stop {
            return Ok(());
        }
    }
}

/// Write one answer as a framed line and flush it.
///
/// A response that cannot be encoded -- a world the node-file serializer rejects
/// is the realistic case -- is reported as an unencodable answer rather than
/// dropping the connection, so the host learns which call failed and the session
/// stays alive.
fn write_frame(writer: &mut impl Write, answer: &ResponseEnvelope) -> io::Result<()> {
    let frame = match ipc::encode(answer) {
        Ok(frame) => frame,
        Err(error) => {
            let fallback = ResponseEnvelope {
                id: answer.id,
                response: Response::Invalid(format!("response could not be encoded: {error}")),
            };
            ipc::encode(&fallback).map_err(io::Error::other)?
        }
    };
    writer.write_all(frame.as_bytes())?;
    writer.flush()
}
