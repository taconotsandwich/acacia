//! The audio asset preview: selecting a sound file or an event plays it once,
//! in an audio engine that belongs to the preview alone.
//!
//! The panel has nothing but text, so there is no transport to press: the
//! selection is the trigger, and the panel says what is playing, or why not.

mod engine;
pub mod graph;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_editor_protocol::routes::api;
use acacia_editor_rs::{
    AssetPreviewAnswer, AssetPreviewProvider, AssetPreviewRequest, EditorContext, EditorEventKind,
    asset_preview_provider, json,
};

use crate::document::host;
use engine::{Command, Open, PreviewWorker, Report, Subject};
pub use engine::{PreviewCounters, PreviewOutput, SharedCounters};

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
}

/// Choose what this session's previews render to, from the next one on. Call
/// on the session thread.
pub fn set_preview_output(output: PreviewOutput) {
    SESSION.with(|session| session.output.set(output));
}

/// What this session's previews hold, readable from any thread and after the
/// session has stopped. Call on the session thread.
pub fn preview_counters() -> Arc<SharedCounters> {
    SESSION.with(|session| session.counters.clone())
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
        if self.play_subscription.is_some() {
            return Ok(());
        }
        let context = EditorContext::current()?;
        let state = context.invoke(api::EDITOR_APPLICATION_PLAY_MODE_STATE, json!({}))?;
        self.playing
            .store(state.as_str() != Some("Edit"), Ordering::Release);
        let playing = self.playing.clone();
        self.play_subscription = Some(context.events.subscribe(
            EditorEventKind::PlayModeChanged,
            move |event| {
                playing.store(
                    event.data.get("state").and_then(|state| state.as_str()) != Some("Edit"),
                    Ordering::Release,
                );
            },
        )?);
        Ok(())
    }

    fn worker(&mut self) -> Result<&PreviewWorker, String> {
        if self.worker.is_none() {
            let counters = SESSION.with(|session| session.counters.clone());
            self.worker = Some(PreviewWorker::spawn(counters, self.playing.clone())?);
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
