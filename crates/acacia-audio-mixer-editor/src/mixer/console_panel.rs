//! The console page. A fader's gesture plays on the game until Apply writes it
//! as one undo step or Cancel puts back what played. The window's update reads
//! the meters, and only while the page is on show.

use acacia_audio_mixer::event::automation::MASTER_BUS;
use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor_rs::ui::presentation::UiActionEvent;
use acacia_editor_rs::ui::{UiActionPayloadData, UiEventId, UiEventPhase, UiPropertyId, UiValueData};
use acacia_editor_rs::{EditorGui, EditorWindow};

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::document::{AudioPanel, PanelError, PanelHost, action_text};

use super::console::{BusSwitch, Console, LiveMix, MixSource, Strip};
use acacia_audio_session_editor::catalog::MIXER_DATA_TYPE;

const METERS: &str = "mixer-console-meters";
const STATUS: &str = "mixer-console-status";
const CLEAR_CLIPS: &str = "mixer-console-clear-clips";
const BUS: &str = "mixer-console-bus";
const BUS_FADER: &str = "mixer-console-bus-fader";
const MUTE: &str = "mixer-console-mute";
const SOLO: &str = "mixer-console-solo";
const PAUSE: &str = "mixer-console-pause";
const VCA: &str = "mixer-console-vca";
const VCA_FADER: &str = "mixer-console-vca-fader";
const APPLY: &str = "mixer-console-apply";
const CANCEL: &str = "mixer-console-cancel";

const NO_GAME: &str = "No game is playing. The meters read a playing game.";

acacia_editor_rs::package_asset!("mixer/console.html");

audio_panel! {
    id: "acacia-audio.mixer.console",
    title: "Console",
    data_type: MIXER_DATA_TYPE,
    document: "package://acacia-audio/mixer/console.html",
    landmark: METERS,
    order: 3,
    actions: &[
        CLEAR_CLIPS, BUS, BUS_FADER, MUTE, SOLO, PAUSE, VCA, VCA_FADER, APPLY, CANCEL,
    ],
    make: || Box::<ConsolePanel>::default(),
}

/// What outlives any one panel: a panel goes when another mounts, and the
/// window's update still reaches this.
#[derive(Default)]
struct ConsoleBench {
    injected: Option<Rc<dyn MixSource>>,
    link: Option<Rc<dyn MixSource>>,
    console: Console,
    meters: String,
    status: String,
}

thread_local! {
    static BENCH: RefCell<ConsoleBench> = RefCell::default();
}

/// Answer this session's console and racks from `source`. Call on the session
/// thread.
pub fn set_mix_source(source: Rc<dyn MixSource>) {
    BENCH.with_borrow_mut(|bench| bench.injected = Some(source));
}

/// What [`set_mix_source`] set.
pub(super) fn injected_source() -> Option<Rc<dyn MixSource>> {
    BENCH.with_borrow(|bench| bench.injected.clone())
}

/// What a page reads the game through: the injected source, or the link `held`
/// keeps, because a link tells only of the edits it sent itself.
pub(super) fn page_source(held: &mut Option<Rc<dyn MixSource>>) -> Result<Rc<dyn MixSource>, String> {
    if let Some(source) = injected_source().or_else(|| held.clone()) {
        return Ok(source);
    }
    let link: Rc<dyn MixSource> = Rc::new(LiveMix::shared().map_err(|error| error.to_string())?);
    *held = Some(link.clone());
    Ok(link)
}

impl ConsoleBench {
    fn source(&mut self) -> Result<Rc<dyn MixSource>, String> {
        if let Some(source) = self.injected.clone().or_else(|| self.link.clone()) {
            return Ok(source);
        }
        let link: Rc<dyn MixSource> = Rc::new(LiveMix::shared().map_err(|error| error.to_string())?);
        self.link = Some(link.clone());
        Ok(link)
    }

    /// Off show: read nothing, and let go of the link once nothing is owed.
    fn rest(&mut self) -> Result<(), String> {
        self.meters.clear();
        self.status.clear();
        if self.console.owes() {
            let source = self.source()?;
            source.update();
            self.console.flush(&*source);
        }
        if !self.console.owes() {
            self.link = None;
        }
        Ok(())
    }

    fn refresh(&mut self) -> Result<[(&'static str, Option<String>); 2], String> {
        let source = self.source()?;
        source.update();
        self.console.flush(&*source);
        let meters = source
            .observation()
            .map_or_else(|| NO_GAME.to_string(), |seen| self.console.meters(&seen.snapshot));
        let status = self.console.status(source.refusal());
        let meters = (self.meters != meters).then(|| {
            self.meters.clone_from(&meters);
            meters
        });
        let status = (self.status != status).then(|| {
            self.status.clone_from(&status);
            status
        });
        Ok([(METERS, meters), (STATUS, status)])
    }

    fn cancel(&mut self) -> Result<(), String> {
        if self.console.gesture().is_some() {
            let source = self.source()?;
            self.console.cancel(&*source);
        }
        Ok(())
    }
}

/// The window has gone out of view, where its update stops too. A gesture does
/// not outlast the view it was made in.
pub(super) fn out_of_view() -> Result<(), String> {
    BENCH.with_borrow_mut(|bench| {
        bench.cancel()?;
        bench.rest()
    })
}

/// Read the game for the page, when the page is what shows. Call from the
/// window's `on_update`.
pub(super) fn update<T: EditorWindow>(gui: &EditorGui<T>) -> Result<(), String> {
    let presentation = gui.presentation()?;
    let shown = match &presentation {
        Some(presentation) => presentation.find_element(METERS)?.is_some(),
        None => false,
    };
    if !shown {
        return BENCH.with_borrow_mut(ConsoleBench::rest);
    }
    let lines = BENCH.with_borrow_mut(ConsoleBench::refresh)?;
    let Some(presentation) = presentation else {
        return Ok(());
    };
    for (id, text) in lines {
        let (Some(text), Some(element)) = (text, presentation.find_element(id)?) else {
            continue;
        };
        presentation.set_text(element, &text)?;
    }
    Ok(())
}

/// The number a slider's action carries.
fn action_number(action: &UiActionEvent<'_>) -> Option<f64> {
    let Ok(UiActionPayloadData::Value(value)) = action.event.payload.data() else {
        return None;
    };
    match value.data() {
        Ok(UiValueData::Number(number)) => Some(number),
        _ => None,
    }
}

#[derive(Default)]
struct ConsolePanel {
    bus: String,
    vca: String,
}

impl ConsolePanel {
    fn bus_strip(&self) -> Strip {
        let name = self.bus.trim();
        Strip::Bus(if name.is_empty() { MASTER_BUS } else { name }.to_string())
    }

    fn vca_strip(&self) -> Strip {
        Strip::Vca(self.vca.trim().to_string())
    }

    /// Set the fader to the open gesture on its strip, or else to the file.
    fn show_fader(
        host: &PanelHost<'_>,
        id: &str,
        strip: &Strip,
        open: Option<f32>,
    ) -> Result<Option<String>, PanelError> {
        let (volume_db, problem) = match open.map_or_else(
            || {
                strip
                    .authored_db(host.document.text())
                    .map_err(|error| error.to_string())
            },
            Ok,
        ) {
            Ok(volume_db) => (volume_db, None),
            Err(problem) => (0.0, Some(problem)),
        };
        if let Some(element) = host.presentation.find_element(id).map_err(PanelError::Ui)? {
            host.presentation
                .set_number(element, f64::from(volume_db))
                .map_err(PanelError::Ui)?;
        }
        Ok(problem)
    }

    fn switch(&self, switch: BusSwitch) -> Result<(), String> {
        let Strip::Bus(bus) = self.bus_strip() else {
            return Ok(());
        };
        BENCH.with_borrow_mut(|bench| {
            let source = bench.source()?;
            bench
                .console
                .send_switch(&*source, &bus, switch)
                .map_err(|error| error.to_string())
        })
    }

    fn click(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), PanelError> {
        match id {
            APPLY => {
                let plan = BENCH
                    .with_borrow(|bench| bench.console.plan_apply(host.document.text()))
                    .map_err(|error| PanelError::InvalidInput(error.to_string()))?;
                if let Some((label, edits)) = plan
                    && host.document.edit_fields(&label, &edits)?
                {
                    BENCH.with_borrow_mut(|bench| bench.console.applied());
                }
            }
            CANCEL => BENCH
                .with_borrow_mut(ConsoleBench::cancel)
                .map_err(PanelError::InvalidInput)?,
            CLEAR_CLIPS => BENCH.with_borrow_mut(|bench| bench.console.clear_clips()),
            MUTE => self.switch(BusSwitch::Mute).map_err(PanelError::InvalidInput)?,
            SOLO => self.switch(BusSwitch::Solo).map_err(PanelError::InvalidInput)?,
            PAUSE => self.switch(BusSwitch::Pause).map_err(PanelError::InvalidInput)?,
            _ => {}
        }
        self.present(host)
    }
}

impl AudioPanel for ConsolePanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let gesture = BENCH.with_borrow(|bench| bench.console.gesture().cloned());
        let open_on = |strip: &Strip| {
            gesture
                .as_ref()
                .filter(|gesture| gesture.strip == *strip)
                .map(|gesture| gesture.volume_db)
        };
        let bus = self.bus_strip();
        let mut problem = Self::show_fader(host, BUS_FADER, &bus, open_on(&bus))?;
        let vca = self.vca_strip();
        if !self.vca.trim().is_empty() {
            problem = Self::show_fader(host, VCA_FADER, &vca, open_on(&vca))?.or(problem);
        }
        let status = BENCH.with_borrow_mut(|bench| {
            bench.meters.clear();
            let status = problem.unwrap_or_else(|| bench.console.status(None));
            bench.status.clone_from(&status);
            status
        });
        host.set_text(STATUS, &status)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiActionEvent<'_>) -> Result<(), PanelError> {
        let id = action
            .authored_id()
            .map_err(|error| PanelError::Ui(error.to_string()))?
            .to_string();
        let subject = action.event.subject;
        match action.event.what() {
            (UiEventId::Input, UiEventPhase::End) if subject == UiPropertyId::TEXT.value() => {
                let text = action_text(&action)?.unwrap_or_default();
                match id.as_str() {
                    BUS => self.bus = text,
                    VCA => self.vca = text,
                    _ => return Ok(()),
                }
                self.present(host)
            }
            (UiEventId::Input, UiEventPhase::End) if subject == UiPropertyId::VALUE.value() => {
                let strip = match id.as_str() {
                    BUS_FADER => self.bus_strip(),
                    VCA_FADER => self.vca_strip(),
                    _ => return Ok(()),
                };
                let Some(volume_db) = action_number(&action) else {
                    return Ok(());
                };
                strip
                    .authored_db(host.document.text())
                    .map_err(|error| PanelError::InvalidInput(error.to_string()))?;
                let status = BENCH
                    .with_borrow_mut(|bench| {
                        let source = bench.source()?;
                        bench.console.move_fader(&*source, strip, volume_db as f32);
                        let status = bench.console.status(source.refusal());
                        bench.status.clone_from(&status);
                        Ok::<_, String>(status)
                    })
                    .map_err(PanelError::InvalidInput)?;
                host.set_text(STATUS, &status)
            }
            (UiEventId::Click, UiEventPhase::End) => self.click(host, &id),
            _ => Ok(()),
        }
    }
}

impl Drop for ConsolePanel {
    fn drop(&mut self) {
        let _ = BENCH.try_with(|bench| {
            if let Ok(mut bench) = bench.try_borrow_mut() {
                let _ = bench.cancel();
            }
        });
    }
}

#[cfg(test)]
#[path = "../tests/mixer/console_panel.rs"]
mod tests;
