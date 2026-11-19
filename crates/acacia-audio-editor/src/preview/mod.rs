//! The audio asset preview: selecting a sound file or an event opens its clip,
//! in an audio engine that belongs to the preview alone.
//!
//! Selecting plays nothing. The panel has nothing but text, so it says what the
//! clip is, and the Clip Audition window has the transport.

mod audition;
mod counters;
mod engine;
#[cfg(feature = "graph")]
pub mod graph;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Weak};

use acacia_editor_protocol::routes::api;
use acacia_editor_rs::{
    AssetPreviewAnswer, AssetPreviewProvider, AssetPreviewRequest, EditorContext, EditorEventKind,
    asset_preview_provider, json,
};

use crate::document::host;
pub(crate) use audition::codec_of;
pub use audition::{
    Audition, AuditionClip, AuditionSettings, AuditionStatus, PreviewOutput, Transport,
};
pub use counters::{PreviewCounters, SharedCounters};
use engine::{Command, Open, PreviewWorker, Report, Subject};

use crate::event::EVENT_DATA_TYPE;

thread_local! {
    /// The preview of the session on this thread, which outlives its provider
    /// so a test can see what a stopped one left behind.
    static SESSION: Session = Session::default();
}

#[derive(Default)]
struct Session {
    output: Cell<PreviewOutput>,
    counters: Arc<SharedCounters>,
    /// The thread of the provider running now, which the provider alone keeps.
    commands: RefCell<Weak<Sender<Command>>>,
}

/// Choose what this session's previews render to, from the next one on. Call
/// on the session thread.
pub fn set_preview_output(output: PreviewOutput) {
    SESSION.with(|session| session.output.set(output));
}

/// What previews render to. Anything else on the session thread that needs an
/// output takes the same one. Call on the session thread.
pub fn preview_output() -> PreviewOutput {
    SESSION.with(|session| session.output.get())
}

/// What this session's previews hold, readable from any thread and after the
/// session has stopped. Call on the session thread.
pub fn preview_counters() -> Arc<SharedCounters> {
    SESSION.with(|session| session.counters.clone())
}

/// The clip the preview has open and what it is doing with it. Call on the
/// session thread.
pub fn audition_status() -> AuditionStatus {
    SESSION.with(|session| session.counters.status())
}

/// Ask something of the clip the preview has open, and whether a preview was
/// there to hear it. Call on the session thread.
pub fn audition(action: Audition) -> bool {
    SESSION
        .with(|session| session.commands.borrow().upgrade())
        .is_some_and(|commands| commands.send(Command::Audition(action)).is_ok())
}

/// Keep `playing` true while the game has the output, until the returned
/// subscription is given up.
pub(crate) fn follow_play(playing: &Arc<AtomicBool>) -> Result<u64, String> {
    let context = EditorContext::current()?;
    let state = context.invoke(api::EDITOR_APPLICATION_PLAY_MODE_STATE, json!({}))?;
    playing.store(state.as_str() != Some("Edit"), Ordering::Release);
    let playing = playing.clone();
    context
        .events
        .subscribe(EditorEventKind::PlayModeChanged, move |event| {
            playing.store(
                event.data.get("state").and_then(|state| state.as_str()) != Some("Edit"),
                Ordering::Release,
            );
        })
}

#[derive(Default)]
pub struct AudioPreview {
    worker: Option<PreviewWorker>,
    open: HashSet<u64>,
    answers: HashMap<u64, Result<AssetPreviewAnswer, String>>,
    playing: Arc<AtomicBool>,
    /// Follows Play from the first preview on, so that the game has the output.
    play_subscription: Option<u64>,
}

impl AudioPreview {
    fn follow_play(&mut self) -> Result<(), String> {
        if self.play_subscription.is_none() {
            self.play_subscription = Some(follow_play(&self.playing)?);
        }
        Ok(())
    }

    fn worker(&mut self) -> Result<&PreviewWorker, String> {
        if self.worker.is_none() {
            let counters = SESSION.with(|session| session.counters.clone());
            let worker = PreviewWorker::spawn(counters, self.playing.clone())?;
            SESSION.with(|session| *session.commands.borrow_mut() = worker.commander());
            self.worker = Some(worker);
        }
        Ok(self.worker.as_ref().expect("just started"))
    }

    /// Take what the thread has said. Should it have died, what it was doing
    /// has failed and the next preview starts another.
    fn hear_worker(&mut self) {
        let Some(worker) = &self.worker else {
            return;
        };
        let mut heard = Vec::new();
        let dead = loop {
            match worker.report() {
                Ok(Some(report)) => heard.push(report),
                Ok(None) => break false,
                Err(()) => break true,
            }
        };
        for report in heard {
            self.hear(report);
        }
        if dead {
            self.worker = None;
            for request in &self.open {
                self.answers
                    .entry(*request)
                    .or_insert_with(|| Err("The audio preview stopped unexpectedly.".to_owned()));
            }
        }
    }

    fn hear(&mut self, report: Report) {
        match report {
            Report::Ready {
                request,
                detail,
                message,
            } if self.open.contains(&request) => {
                self.answers.insert(
                    request,
                    Ok(AssetPreviewAnswer::ready(request, detail, message)),
                );
            }
            Report::Failed { request, error } if self.open.contains(&request) => {
                self.answers.insert(request, Err(error));
            }
            Report::Resolve { request, reference } if self.open.contains(&request) => {
                let path = match host::asset(&reference) {
                    Ok(Some(asset)) => Ok(asset.path),
                    Ok(None) => Err(format!("Reference '{reference}' names no asset.")),
                    Err(error) => Err(error),
                };
                if let Some(worker) = &self.worker {
                    worker.send(Command::Resolved { request, path });
                }
            }
            Report::Ready { .. } | Report::Failed { .. } | Report::Resolve { .. } => {}
        }
    }
}

#[asset_preview_provider(
    "acacia-audio.preview",
    name = "Audio Preview",
    data_types = ["acacia.audio.audioevent"],
    extensions = [".wav", ".ogg", ".opus", ".flac", ".qoa", ".mp3"]
)]
impl AssetPreviewProvider for AudioPreview {
    fn open(&mut self, request: &AssetPreviewRequest) -> Result<AssetPreviewAnswer, String> {
        self.follow_play()?;
        let subject = match request.asset.data_type.as_deref() {
            Some(EVENT_DATA_TYPE) => Subject::Event,
            _ => Subject::Clip,
        };
        let open = Open {
            request: request.request,
            project: PathBuf::from(&request.project),
            path: request.asset.path.clone(),
            subject,
            output: SESSION.with(|session| session.output.get()),
        };
        self.hear_worker();
        if !self.worker()?.send(Command::Open(open)) {
            return Err("The audio preview stopped unexpectedly.".to_owned());
        }
        self.open.insert(request.request);
        Ok(AssetPreviewAnswer::pending(request.request))
    }

    fn poll(&mut self, request: u64) -> Result<AssetPreviewAnswer, String> {
        self.hear_worker();
        self.answers
            .remove(&request)
            .unwrap_or_else(|| Ok(AssetPreviewAnswer::pending(request)))
    }

    fn release(&mut self, request: u64) -> Result<(), String> {
        self.open.remove(&request);
        self.answers.remove(&request);
        if let Some(worker) = &self.worker {
            worker.send(Command::Release(request));
        }
        Ok(())
    }
}

impl Drop for AudioPreview {
    fn drop(&mut self) {
        if let (Some(subscription), Ok(context)) =
            (self.play_subscription, EditorContext::current())
        {
            context.events.unsubscribe(subscription);
        }
    }
}

#[cfg(test)]
#[path = "../tests/preview.rs"]
mod tests;
