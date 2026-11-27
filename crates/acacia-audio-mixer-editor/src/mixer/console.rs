//! The console, away from any window: what a fader gesture plays and what it
//! writes, and how the game's meters read.
//!
//! A gesture plays on the game and writes nothing until it is applied. Mute,
//! solo and pause are no part of the mixer's settings, so they only ever act on
//! the game playing now.

use acacia_audio_mixer::event::automation::MASTER_BUS;
use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_audio::{AudioInspection, AudioLiveEdit, Fade};
use acacia_audio_mixer::config::db_to_linear;

use acacia_audio_session_editor::document::FieldEdit;
use acacia_audio_session_editor::live::{
    LiveCommandId, LiveCommandState, LiveLink, LiveObservation,
};

use super::plans::{plan_set_vca_volume, plan_set_volume};
use acacia_audio_session_editor::catalog::load_mixer;

const CLIPPED: f32 = 1.0;

/// The game a console answers to.
pub trait MixSource {
    /// Take in what the connection has heard. Only a console on show calls it.
    fn update(&self);
    fn observation(&self) -> Option<Arc<LiveObservation>>;
    fn send(&self, edit: AudioLiveEdit) -> Result<(), String>;
    /// Why the last edit sent did not land, when it did not.
    fn refusal(&self) -> Option<String>;
}

/// The session's live link as a console's game.
pub struct LiveMix {
    link: LiveLink,
    last: Cell<Option<LiveCommandId>>,
}

impl LiveMix {
    /// For use inside an editor callback.
    pub fn shared() -> Result<Self, String> {
        Ok(Self {
            link: LiveLink::shared()?,
            last: Cell::new(None),
        })
    }
}

impl MixSource for LiveMix {
    fn update(&self) {
        self.link.update();
    }

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        self.link.observation()
    }

    fn send(&self, edit: AudioLiveEdit) -> Result<(), String> {
        self.last.set(Some(self.link.send(edit)?));
        Ok(())
    }

    fn refusal(&self) -> Option<String> {
        match self.link.command(self.last.get()?)? {
            LiveCommandState::Rejected { message, .. } => Some(message),
            LiveCommandState::Lost { reason } => Some(reason),
            _ => None,
        }
    }
}

/// What a fader moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Strip {
    Bus(String),
    Vca(String),
}

impl Strip {
    /// What the file holds for this strip.
    pub fn authored_db(&self, text: &str) -> Result<f32, String> {
        let config = load_mixer(text)?;
        match self {
            Self::Bus(name) if name == MASTER_BUS => Ok(config.master.volume_db),
            Self::Bus(name) => config
                .buses
                .iter()
                .find(|bus| bus.name == *name)
                .map(|bus| bus.volume_db)
                .ok_or_else(|| format!("The mixer declares no bus '{name}'.")),
            Self::Vca(name) => config
                .vcas
                .iter()
                .find(|vca| vca.name == *name)
                .map(|vca| vca.volume_db)
                .ok_or_else(|| format!("The mixer declares no VCA '{name}'.")),
        }
    }

    fn plan(&self, text: &str, volume_db: f32) -> Result<Vec<FieldEdit>, String> {
        match self {
            Self::Bus(name) => plan_set_volume(text, name, volume_db),
            Self::Vca(name) => plan_set_vca_volume(text, name, volume_db),
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Bus(name) => format!("Set {name} volume"),
            Self::Vca(name) => format!("Set VCA {name} volume"),
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::Bus(name) | Self::Vca(name) => name,
        }
    }

    /// The gain the game plays this strip at.
    fn live_gain(&self, mix: &AudioInspection) -> Option<f32> {
        match self {
            Self::Bus(name) => mix
                .buses
                .iter()
                .find(|bus| bus.path == *name)
                .map(|bus| bus.volume),
            Self::Vca(name) => mix
                .vcas
                .iter()
                .find(|vca| vca.name == *name)
                .map(|vca| vca.volume),
        }
    }

    fn live_edit(&self, mix: &AudioInspection, volume: f32) -> Option<AudioLiveEdit> {
        match self {
            Self::Bus(name) => {
                mix.buses
                    .iter()
                    .find(|bus| bus.path == *name)
                    .map(|bus| AudioLiveEdit::BusVolume {
                        bus: bus.id,
                        volume,
                        fade: Fade::NONE,
                    })
            }
            Self::Vca(name) => {
                mix.vcas
                    .iter()
                    .find(|vca| vca.name == *name)
                    .map(|vca| AudioLiveEdit::VcaVolume {
                        vca: vca.id,
                        volume,
                        fade: Fade::NONE,
                    })
            }
        }
    }
}

/// A fader on its way from what the game was playing to where it is now.
#[derive(Clone, Debug, PartialEq)]
pub struct Gesture {
    pub strip: Strip,
    pub volume_db: f32,
    /// What the game played when the gesture began.
    restore: Option<f32>,
}

/// One of a bus's switches on the playing game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusSwitch {
    Mute,
    Solo,
    Pause,
}

/// The edit that flips `switch` on `bus` from where the game has it.
pub fn switch_edit(
    mix: &AudioInspection,
    bus: &str,
    switch: BusSwitch,
) -> Result<AudioLiveEdit, String> {
    let found = mix
        .buses
        .iter()
        .find(|candidate| candidate.path == bus)
        .ok_or_else(|| format!("The playing game has no bus '{bus}'."))?;
    Ok(match switch {
        BusSwitch::Mute => AudioLiveEdit::BusMute {
            bus: found.id,
            muted: !found.muted,
        },
        BusSwitch::Solo => AudioLiveEdit::BusSolo {
            bus: found.id,
            soloed: !found.soloed,
        },
        BusSwitch::Pause => AudioLiveEdit::BusPause {
            bus: found.id,
            paused: !found.paused,
        },
    })
}

/// A level as the meters and faders read it.
pub fn level_text(gain: f32) -> String {
    if gain <= 0.0 {
        "-inf dB".to_string()
    } else {
        format!("{:.1} dB", 20.0 * gain.log10())
    }
}

/// The console's state over any number of gestures.
#[derive(Default)]
pub struct Console {
    gesture: Option<Gesture>,
    /// The newest edit the connection would not take yet.
    owed: Option<AudioLiveEdit>,
    /// Buses that have clipped since the clips were last cleared.
    clips: BTreeSet<String>,
    problem: Option<String>,
}

impl Console {
    pub fn gesture(&self) -> Option<&Gesture> {
        self.gesture.as_ref()
    }

    pub fn owes(&self) -> bool {
        self.owed.is_some()
    }

    /// Move `strip`'s fader. The first move opens a gesture, and closes the one
    /// another strip had open the way a cancel does.
    pub fn move_fader(&mut self, source: &dyn MixSource, strip: Strip, volume_db: f32) {
        if self
            .gesture
            .as_ref()
            .is_some_and(|open| open.strip != strip)
        {
            self.cancel(source);
        }
        let observed = source.observation();
        let mix = observed.as_ref().map(|observed| &*observed.snapshot);
        let gesture = self.gesture.get_or_insert_with(|| Gesture {
            strip: strip.clone(),
            volume_db,
            restore: mix.and_then(|mix| strip.live_gain(mix)),
        });
        gesture.volume_db = volume_db;
        let edit = mix.and_then(|mix| strip.live_edit(mix, db_to_linear(volume_db)));
        if let Some(edit) = edit {
            self.play(source, edit);
        }
    }

    /// Put back what the game was playing and forget the gesture. The file was
    /// never touched.
    pub fn cancel(&mut self, source: &dyn MixSource) {
        let Some(gesture) = self.gesture.take() else {
            return;
        };
        self.owed = None;
        let observed = source.observation();
        let edit = gesture.restore.and_then(|restore| {
            let observed = observed.as_ref()?;
            gesture.strip.live_edit(&observed.snapshot, restore)
        });
        if let Some(edit) = edit {
            self.play(source, edit);
        }
    }

    /// The one transaction the open gesture writes: its label and its edits.
    pub fn plan_apply(&self, text: &str) -> Result<Option<(String, Vec<FieldEdit>)>, String> {
        let Some(gesture) = &self.gesture else {
            return Ok(None);
        };
        let plan = gesture.strip.plan(text, gesture.volume_db)?;
        Ok(Some((gesture.strip.label(), plan)))
    }

    /// The gesture is in the file now: the game keeps what it plays.
    pub fn applied(&mut self) {
        self.gesture = None;
    }

    /// Send the edit the connection would not take before.
    pub fn flush(&mut self, source: &dyn MixSource) {
        if let Some(edit) = self.owed.take() {
            self.play(source, edit);
        }
    }

    fn play(&mut self, source: &dyn MixSource, edit: AudioLiveEdit) {
        match source.send(edit.clone()) {
            Ok(()) => self.problem = None,
            Err(problem) => {
                self.owed = Some(edit);
                self.problem = Some(problem);
            }
        }
    }

    pub fn send_switch(
        &mut self,
        source: &dyn MixSource,
        bus: &str,
        switch: BusSwitch,
    ) -> Result<(), String> {
        let observed = source
            .observation()
            .ok_or("No game is playing: mute, solo and pause act on a playing game.")?;
        self.play(source, switch_edit(&observed.snapshot, bus, switch)?);
        Ok(())
    }

    pub fn clear_clips(&mut self) {
        self.clips.clear();
    }

    /// What the game's meters read, one line for a bus or a VCA. A bus that
    /// clips stays marked until the clips are cleared.
    pub fn meters(&mut self, mix: &AudioInspection) -> String {
        let mut lines = Vec::with_capacity(mix.buses.len() + mix.vcas.len());
        for bus in &mix.buses {
            let peak = bus.meter.peak_level();
            if peak >= CLIPPED {
                self.clips.insert(bus.path.clone());
            }
            let mut line = format!(
                "{}: peak {} rms {} fader {}",
                bus.path,
                level_text(peak),
                level_text(bus.meter.rms_level()),
                level_text(bus.volume)
            );
            for (on, mark) in [
                (bus.muted, " muted"),
                (bus.soloed, " soloed"),
                (bus.paused, " paused"),
                (self.clips.contains(&bus.path), " CLIP"),
            ] {
                if on {
                    line.push_str(mark);
                }
            }
            lines.push(line);
        }
        for vca in &mix.vcas {
            lines.push(format!(
                "VCA {}: fader {}",
                vca.name,
                level_text(vca.volume)
            ));
        }
        lines.join("\n")
    }

    /// Where the open gesture stands, and what stood in its way.
    pub fn status(&self, refusal: Option<String>) -> String {
        let mut parts = Vec::new();
        if let Some(gesture) = &self.gesture {
            parts.push(format!(
                "{} at {:.1} dB: Apply writes it, Cancel puts back what played.",
                gesture.strip.name(),
                gesture.volume_db
            ));
        }
        if let Some(problem) = self.problem.as_ref().or(refusal.as_ref()) {
            parts.push(format!("The game did not take the last edit: {problem}"));
        }
        parts.join(" ")
    }
}
