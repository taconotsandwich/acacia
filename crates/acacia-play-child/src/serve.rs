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
//!
//! A reader thread turns input lines into frames, so the thread that owns the
//! backend can sleep until either the next frame of a running game is due or
//! the host writes, whichever comes first.

use std::io::{self, BufRead, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;

use acacia_asset::RuntimeRole;
use acacia_editor_play::PlayModeBackend;
use acacia_editor_play::frame_handles::FrameHandleReceiver;
use acacia_editor_play::ipc::{self, Request, RequestEnvelope, Response, ResponseEnvelope};
use acacia_process_supervisor::MAX_LINE_FRAME_BYTES;

use crate::play_loop::PlayLoop;

/// One line of input, decoded off the backend's thread: the request, or why
/// the line is not one.
type Frame = Result<RequestEnvelope, String>;

/// Whether the service loop goes on after a frame.
#[derive(PartialEq, Eq)]
enum Flow {
    Continue,
    Stop,
}

/// Serve `backend` over one pair of framed streams until the input ends or a
/// shutdown is requested. `role` is the one this program plays, which the
/// answer to an entry states. Slot memories the editor shares arrive on `frames`.
///
/// The only errors reported are transport errors: a request that the backend
/// refuses, and a frame that is not a request at all, are both answered on the
/// wire.
pub fn run(
    reader: impl BufRead + Send + 'static,
    mut writer: impl Write,
    backend: &mut dyn PlayModeBackend,
    role: RuntimeRole,
    frames: Option<FrameHandleReceiver>,
) -> io::Result<()> {
    let (lines, inbox) = mpsc::channel();
    thread::Builder::new()
        .name("play-child-input".to_string())
        .spawn(move || read_frames(reader, &lines))?;

    let mut play = PlayLoop::new(role, frames);
    loop {
        // A due frame is ticked before the next request is served, so a host
        // that writes without pause cannot stall a running game.
        let received = match play.tick_if_due(backend) {
            Some(wait) => inbox.recv_timeout(wait),
            None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let frame = match received {
            Ok(frame) => frame?,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        if serve_frame(frame, &mut writer, &mut play, backend)? == Flow::Stop {
            return Ok(());
        }
    }
}

/// Read framed lines until the input ends, which drops `frames` and so tells the
/// service loop.
fn read_frames(mut reader: impl BufRead, frames: &mpsc::Sender<io::Result<Frame>>) {
    let mut line = Vec::new();
    loop {
        line.clear();
        let frame = match reader.read_until(b'\n', &mut line) {
            Ok(0) => return,
            // Bytes, not a `String`: a host that writes something that is not
            // even text must get an answer like any other unreadable frame,
            // rather than ending the session on a decoding error the loop never
            // sees.
            Ok(_) => {
                Ok(ipc::decode::<RequestEnvelope>(&String::from_utf8_lossy(&line)).map_err(|error| error.to_string()))
            }
            Err(error) => Err(error),
        };
        let failed = frame.is_err();
        if frames.send(frame).is_err() || failed {
            return;
        }
    }
}

fn serve_frame(
    frame: Frame,
    writer: &mut impl Write,
    play: &mut PlayLoop,
    backend: &mut dyn PlayModeBackend,
) -> io::Result<Flow> {
    let envelope = match frame {
        Ok(envelope) => envelope,
        Err(error) => {
            write_frame(writer, &ResponseEnvelope::invalid(error))?;
            return Ok(Flow::Continue);
        }
    };
    let flow = match envelope.request {
        Request::Shutdown => Flow::Stop,
        _ => Flow::Continue,
    };
    match envelope.id {
        Some(id) => {
            let response = play.handle(envelope.request, backend);
            write_frame(writer, &ResponseEnvelope::to(id, response))?;
        }
        None => play.take(envelope.request, backend),
    }
    Ok(flow)
}

/// Write one answer as a framed line and flush it.
///
/// The host takes a line longer than [`MAX_LINE_FRAME_BYTES`] for the end of the
/// child, so an answer that needs one, as a profile of many frames does, is
/// refused in its place. So is one that cannot be encoded, as a world the
/// node-file serializer rejects. The host learns which call failed, and the
/// game goes on.
fn write_frame(writer: &mut impl Write, answer: &ResponseEnvelope) -> io::Result<()> {
    let refusal = match ipc::encode(answer) {
        Ok(frame) if frame.len() <= MAX_LINE_FRAME_BYTES => return write_line(writer, &frame),
        Ok(frame) => format!(
            "the answer takes {} bytes and one line holds {MAX_LINE_FRAME_BYTES}; ask for less at once",
            frame.len()
        ),
        Err(error) => format!("the answer could not be encoded: {error}"),
    };
    let refused = ResponseEnvelope {
        id: answer.id,
        response: Response::Invalid(refusal),
    };
    write_line(writer, &ipc::encode(&refused).map_err(io::Error::other)?)
}

fn write_line(writer: &mut impl Write, frame: &str) -> io::Result<()> {
    writer.write_all(frame.as_bytes())?;
    writer.flush()
}
