//! Parameter and game sync authoring in the running editor.

use crate::audio_documents::{AUDIO_WINDOW, Documents, EVENT_PATH};
use crate::*;
use acacia_ui::{UiBindingValue, presentation_binding, presentation_visible};
use acacia_ui_api::UiBindingId;

#[path = "audio_sync/concurrency.rs"]
mod concurrency;
#[path = "audio_sync/game_syncs.rs"]
mod game_syncs;
#[path = "audio_sync/modulators.rs"]
mod modulators;

const TITLE: &str = "audio-doc-title";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const UNDO: &str = "audio-doc-undo";
const REDO: &str = "audio-doc-redo";
const NEXT_PANEL: &str = "audio-doc-next-panel";

/// The event document open in the package's window.
struct EventDocument {
    editor: Documents,
}

impl EventDocument {
    fn open() -> Self {
        Self::open_with(|_| {})
    }

    /// Open it in a project `prepare` has added to.
    fn open_with(prepare: impl FnOnce(&mut acacia_editor::session::EditorSession)) -> Self {
        let mut document = Self {
            editor: Documents::package_window(AUDIO_WINDOW, prepare),
        };
        let opened = document
            .editor
            .thread
            .handle()
            .with_services(|services| {
                let asset = services
                    .session()
                    .borrow()
                    .snapshot()
                    .assets
                    .iter()
                    .find(|asset| asset.path == EVENT_PATH)
                    .cloned()
                    .ok_or_else(|| format!("no asset at {EVENT_PATH}"))?;
                services.open_asset_in_extension_window(&asset)
            })
            .unwrap();
        assert_eq!(opened, Ok(true));
        run_until_idle(&mut document.editor.app);
        document
    }

    fn stop(self) {
        self.editor.stop();
    }

    /// Step to the panel titled `title`, however many panels stand before it.
    fn show_panel(&mut self, title: &str) {
        let ending = format!(" - {title}");
        for _ in 0..32 {
            self.editor
                .settle("a panel shows", |editor| !editor.shown(TITLE).is_empty());
            let current = self.editor.shown(TITLE);
            if current.ends_with(&ending) {
                return;
            }
            self.click(NEXT_PANEL);
            self.editor.settle("the next panel mounts", |editor| {
                editor.shown(TITLE) != current
            });
        }
        panic!("the event has no panel titled {title}");
    }

    fn canvas(editor: &Documents, id: &str) -> Option<acacia_core::Entity> {
        editor
            .app
            .world
            .resource::<UiDocumentStore>()
            .iter()
            .find(|(_, document)| document.element_handle(id).is_some())
            .map(|(canvas, _)| *canvas)
    }

    fn disk(&self) -> String {
        std::fs::read_to_string(self.editor.project.path().join(EVENT_PATH)).unwrap()
    }

    fn shown(&self, id: &str) -> String {
        self.editor.shown(id)
    }

    fn undo_label(&self) -> String {
        self.editor
            .thread
            .handle()
            .read()
            .snapshot
            .undo_label
            .clone()
    }

    fn settle_shown(&mut self, id: &str, part: &str) {
        self.editor
            .settle(&format!("{id} shows {part:?}"), |editor| {
                editor.shown(id).contains(part)
            });
    }

    fn settle_diagnostic(&mut self, part: &str) {
        self.settle_shown(DIAGNOSTICS, part);
    }

    fn settle_disk(&mut self, text: &str) {
        let path = self.editor.project.path().join(EVENT_PATH);
        self.editor.settle("the file holds its text", |_| {
            std::fs::read_to_string(&path).unwrap() == text
        });
    }

    fn settle_changed(&mut self, from: &str) {
        let path = self.editor.project.path().join(EVENT_PATH);
        self.editor.settle("the file changes", |_| {
            std::fs::read_to_string(&path).unwrap() != from
        });
    }

    fn settle_absent(&mut self, id: &str, part: &str) {
        self.editor
            .settle(&format!("{id} no longer shows {part:?}"), |editor| {
                !editor.shown(id).contains(part)
            });
    }

    fn settle_line(&mut self, what: &str, done: impl Fn(&str) -> bool) {
        self.editor.settle(what, |editor| done(&Self::line(editor)));
    }

    fn type_into(&mut self, id: &str, value: &str) {
        self.editor.settle(&format!("{id} is shown"), |editor| {
            Self::canvas(editor, id).is_some()
        });
        let canvas = Self::canvas(&self.editor, id).unwrap();
        let source = {
            let store = self.editor.app.world.resource::<UiDocumentStore>();
            let document = store.get(canvas).unwrap();
            let element = document.element_handle(id).unwrap();
            acacia_ui::UiActionSource::new(document, document.resolve(element).unwrap())
        };
        type_field(&mut self.editor.app, canvas, &source, value);
    }

    fn center(&self, id: &str) -> [f32; 2] {
        let canvas = Self::canvas(&self.editor, id).unwrap();
        let store = self.editor.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let element = document.element_handle(id).unwrap();
        let rect = acacia_ui::presentation_element_rect(&self.editor.app.world, document, element)
            .unwrap();
        assert!(
            rect.width.get() > 0.0 && rect.height.get() > 0.0,
            "{id} has no size"
        );
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    }

    fn click(&mut self, id: &str) {
        self.editor.settle(&format!("{id} is shown"), |editor| {
            Self::canvas(editor, id).is_some()
        });
        let center = self.center(id);
        self.pointer(center, true);
        self.pointer(center, false);
    }

    fn pointer(&mut self, at: [f32; 2], pressed: bool) {
        pointer_frame(&mut self.editor.app, at, pressed);
        run_until_idle(&mut self.editor.app);
    }

    /// Press the handle `id`, travel `by` in five moves, and let go.
    fn drag(&mut self, id: &str, by: [f32; 2]) {
        self.editor
            .settle(&format!("{id} stands visible"), |editor| {
                Self::visible(editor, id)
            });
        let from = self.center(id);
        self.pointer(from, true);
        for step in 1..=5 {
            let part = step as f32 / 5.0;
            self.pointer([from[0] + by[0] * part, from[1] + by[1] * part], true);
        }
        self.pointer([from[0] + by[0], from[1] + by[1]], false);
    }

    fn visible(editor: &Documents, id: &str) -> bool {
        let Some(canvas) = Self::canvas(editor, id) else {
            return false;
        };
        let store = editor.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        presentation_visible(document, document.element_handle(id).unwrap()).unwrap_or(false)
    }

    /// The line the mounted document draws.
    fn line(editor: &Documents) -> String {
        let Some(canvas) = Self::canvas(editor, "sync-curve-line") else {
            return String::new();
        };
        let store = editor.app.world.resource::<UiDocumentStore>();
        match presentation_binding(
            store.get(canvas).unwrap(),
            UiBindingId::from_name("sync-curve-line"),
        ) {
            Ok(Some(UiBindingValue::Text(path))) => path.to_string(),
            _ => String::new(),
        }
    }

    /// Set a parameter through the panel's fields.
    fn set_parameter(&mut self, fields: &[(&str, &str)]) {
        for (field, value) in fields {
            self.type_into(&format!("sync-parameter-{field}"), value);
        }
        self.click("sync-parameter-set");
    }

    fn add_automation(&mut self, parameter: &str, target: &str) {
        self.type_into("sync-automation-parameter", parameter);
        self.type_into("sync-automation-target", target);
        self.click("sync-automation-add");
    }
}

#[test]
fn parameters_are_authored_through_the_event_document() {
    let _turn = managed_session_turn();
    let mut document = EventDocument::open();
    document.show_panel("Parameters");
    document.settle_shown("sync-parameter-builtins", "Distance");
    let opened = document.disk();

    // What the runtime refuses never reaches the file.
    document.set_parameter(&[
        ("name", "tension"),
        ("kind", "continuous"),
        ("min", "5"),
        ("max", "1"),
        ("default", "2"),
    ]);
    document.settle_diagnostic("below min");
    assert_eq!(document.disk(), opened);
    document.set_parameter(&[("max", "ten")]);
    document.settle_diagnostic("Maximum 'ten'");
    assert_eq!(document.disk(), opened);

    // A continuous parameter at its boundaries.
    document.set_parameter(&[("min", "0"), ("max", "1"), ("default", "1")]);
    document.settle_shown(
        "sync-parameter-list",
        "tension: continuous 0 to 1, default 1",
    );
    let continuous = document.disk();
    assert!(
        continuous.contains("# Footsteps on every surface."),
        "{continuous}"
    );
    assert!(continuous.contains("tension"), "{continuous}");
    assert_eq!(document.undo_label(), "Set Parameter");

    // A labeled one, global, with labels as written.
    document.set_parameter(&[
        ("name", "surface"),
        ("kind", "labeled"),
        ("labels", "Grass\nWet, slick stone\n石畳"),
        ("default", "Sand"),
    ]);
    document.settle_diagnostic("'Sand'");
    assert_eq!(document.disk(), continuous);
    document.set_parameter(&[("default", "Wet, slick stone"), ("scope", "global")]);
    document.settle_shown("sync-parameter-list", "surface: labeled");
    let labeled = document.disk();
    assert!(
        labeled.contains("Wet, slick stone") && labeled.contains("石畳"),
        "{labeled}"
    );
    assert!(labeled.contains("GLOBAL"), "{labeled}");

    // A discrete one, and typing a known name brings its fields up.
    document.set_parameter(&[
        ("name", "stage"),
        ("kind", "discrete"),
        ("min", "1"),
        ("max", "4"),
        ("default", "2"),
        ("scope", "instance"),
    ]);
    document.settle_shown("sync-parameter-list", "stage: discrete 1 to 4");
    document.type_into("sync-parameter-name", "surface");
    document.settle_shown("sync-parameter-labels", "石畳");
    assert_eq!(document.shown("sync-parameter-default"), "Wet, slick stone");
    assert_eq!(document.shown("sync-parameter-scope"), "global");

    // Each change is one undo step, and undo refreshes the panel.
    document.click(UNDO);
    document.settle_disk(&labeled);
    document.settle_absent("sync-parameter-list", "stage");
    document.click(REDO);
    document.settle_shown("sync-parameter-list", "stage: discrete 1 to 4");

    document.type_into("sync-parameter-name", "stage");
    document.click("sync-parameter-remove");
    document.settle_disk(&labeled);
    document.stop();
}

#[test]
fn automation_curves_are_shaped_on_the_control_and_undo_as_one_gesture() {
    let _turn = managed_session_turn();
    let mut document = EventDocument::open();
    document.show_panel("Automation");
    let opened = document.disk();
    document.editor.settle("no curve shows yet", |editor| {
        !EventDocument::visible(editor, "sync-curve-surface")
    });

    // Targets an event cannot drive never reach the file.
    for (parameter, target, reason) in [
        ("Distance", "pitch", "not a target"),
        ("Distance", "bus_volume Music", "every instance"),
        ("Distance", "effect_param 8 0", "slot 8"),
        ("Distance", "send_level Music", "no sends"),
        ("Distance", "layer_volume 2", "no such layer"),
        ("nowhere", "volume", "unknown parameter 'nowhere'"),
    ] {
        document.add_automation(parameter, target);
        document.settle_diagnostic(reason);
        assert_eq!(document.disk(), opened, "{target}");
    }

    // A built-in drives the rate, flat across its range until it is shaped.
    document.add_automation("Direction", "playback_rate");
    document.settle_shown(
        "sync-automation-list",
        "0: Direction -> playback_rate, linear, 2 points",
    );
    document.settle_shown("sync-automation-points", "-180:1, 180:1");
    let added = document.disk();
    assert!(added.contains("# Footsteps on every surface."), "{added}");
    assert_eq!(document.undo_label(), "Add Automation");
    document.editor.settle("the curve shows", |editor| {
        EventDocument::visible(editor, "sync-curve-point-1")
            && !EventDocument::visible(editor, "sync-curve-point-2")
    });
    document.settle_line("the line is drawn", |line| !line.is_empty());
    let flat = EventDocument::line(&document.editor);

    // One drag, however many moves, is one undo step.
    document.drag("sync-curve-point-1", [-100.0, -50.0]);
    document.settle_changed(&added);
    assert_eq!(document.undo_label(), "Move Curve Point");
    let moved = document.disk();
    assert!(moved.contains("# Footsteps on every surface."), "{moved}");
    document.settle_absent("sync-automation-points", ", 180:1");
    document.settle_line("the line moves", |line| line != flat);
    document.click(UNDO);
    document.settle_disk(&added);
    document.settle_shown("sync-automation-points", "-180:1, 180:1");
    document.settle_line("the line comes back", |line| line == flat);
    document.click(REDO);
    document.settle_disk(&moved);

    // A point added on the line, then a shape for the whole curve.
    document.drag("sync-curve-insert-0", [20.0, 10.0]);
    document.settle_shown("sync-automation-list", "3 points");
    assert_eq!(document.undo_label(), "Add Curve Point");
    let inserted = document.disk();
    document.settle_line("the line is drawn", |line| !line.is_empty());
    let line = EventDocument::line(&document.editor);
    document.click("sync-automation-s-curve");
    document.settle_shown("sync-automation-list", "s-curve, 3 points");
    assert_eq!(document.undo_label(), "Change Curve Interpolation");
    assert!(document.disk().contains("s_curve"));
    document.settle_line("the line takes the shape", |shaped| shaped != line);
    document.click(UNDO);
    document.settle_disk(&inserted);
    document.settle_shown("sync-automation-list", "linear, 3 points");

    // Points typed as text, refused then taken; more than the control can hold
    // stay editable as text.
    document.type_into("sync-automation-points", "0:1, 0:2");
    document.click("sync-automation-set");
    document.settle_diagnostic("greater than the previous");
    assert_eq!(document.disk(), inserted);
    document.type_into("sync-automation-points", "-180:0.5, 180:2");
    document.click("sync-automation-set");
    document.settle_shown("sync-automation-list", "linear, 2 points");
    assert_eq!(document.undo_label(), "Edit Automation");
    let many: Vec<String> = (0..13).map(|index| format!("{index}:1")).collect();
    document.type_into("sync-automation-points", &many.join(", "));
    document.click("sync-automation-set");
    document.settle_shown("sync-automation-list", "13 points");
    document.settle_shown("sync-automation-note", "Edit this curve as text");
    document
        .editor
        .settle("the curve leaves the control", |editor| {
            !EventDocument::visible(editor, "sync-curve-surface")
        });
    document.click(UNDO);
    document.settle_shown("sync-automation-list", "2 points");
    document.editor.settle("the curve comes back", |editor| {
        EventDocument::visible(editor, "sync-curve-surface")
    });

    // A second row, chosen by number, and both removed.
    document.add_automation("Distance", "volume");
    document.settle_shown("sync-automation-list", "1: Distance -> volume");
    document.settle_shown("sync-automation-points", "0:1, 100:1");
    document.type_into("sync-automation-row", "0");
    document.settle_shown("sync-automation-parameter", "Direction");
    document.click("sync-automation-remove");
    document.settle_shown("sync-automation-list", "0: Distance -> volume");
    document.click("sync-automation-remove");
    document.settle_absent("sync-automation-list", "Distance");
    let emptied = document.disk();
    assert!(emptied.contains("automation = []"), "{emptied}");
    document.stop();
}

#[test]
fn a_labeled_parameter_drives_a_curve_on_its_whole_values() {
    let _turn = managed_session_turn();
    let mut document = EventDocument::open();
    document.show_panel("Parameters");
    document.set_parameter(&[
        ("name", "surface"),
        ("kind", "labeled"),
        ("labels", "Grass\nStone\nSand"),
        ("default", "Grass"),
    ]);
    document.settle_shown("sync-parameter-list", "surface: labeled");

    document.show_panel("Automation");
    document.add_automation("surface", "transposition");
    document.settle_shown("sync-automation-note", "0 = Grass, 1 = Stone, 2 = Sand");
    document.settle_shown("sync-automation-points", "0:0, 2:0");
    let flat = document.disk();
    document.drag("sync-curve-point-1", [-150.0, -40.0]);
    document.settle_changed(&flat);
    document.settle_absent("sync-automation-points", "0:0, 2:0");
    let points = document.shown("sync-automation-points");
    let x = points
        .split(", ")
        .nth(1)
        .and_then(|point| point.split(':').next())
        .unwrap()
        .parse::<f32>()
        .unwrap();
    assert_eq!(x.fract(), 0.0, "{points}");

    // The parameter a curve reads cannot go out from under it.
    document.show_panel("Parameters");
    let bound = document.disk();
    document.type_into("sync-parameter-name", "surface");
    document.click("sync-parameter-remove");
    document.settle_diagnostic("unknown parameter 'surface'");
    assert_eq!(document.disk(), bound);
    document.stop();
}
