//! The reflection settings document in the running editor: started from the
//! spatial window, through the file and back, held to the runtime's limits.

use crate::audio_documents::Documents;

use super::{
    panel::{CLOSE, DIAGNOSTICS, Panel, REDO, RELOAD, SAVE, STATUS, TITLE, UNDO},
    *,
};

const WINDOW: &str = "acacia-audio.spatial";
const OPEN: &str = "spatial-reflections";
const PATH: &str = "assets/audio/reflections.acaciadata";
const TEMPLATE: &str = "type = \"acacia.audio.audioreflectsettings\"\n";

const ENABLED: &str = "reflect-enabled";
const MAX_ORDER: &str = "reflect-max-order";
const MAX_REFLECTIONS: &str = "reflect-max-reflections";
const MAX_DISTANCE: &str = "reflect-max-distance";
const LEVEL: &str = "reflect-level";

impl Panel {
    /// The spatial window, on the document its hub button opened.
    fn reflections() -> Self {
        let mut panel = Self {
            editor: Documents::package_window(WINDOW, |_| {}),
        };
        panel.click(OPEN);
        panel.settle_reflections();
        panel
    }

    /// The panel, once it presents the document: its switch reads "Off" before.
    fn settle_reflections(&mut self) {
        self.editor.settle("the reflections panel shows", |editor| {
            editor.shown(TITLE).ends_with(" - Reflections")
        });
    }

    fn settings_on_disk(&self) -> String {
        std::fs::read_to_string(self.editor.project.path().join(PATH)).unwrap()
    }
}

#[test]
fn the_window_starts_the_one_document_and_keeps_it() {
    let _turn = managed_session_turn();
    let mut panel = Panel::reflections();
    assert_eq!(panel.settings_on_disk(), TEMPLATE);
    panel.settle_shown(ENABLED, "Off");
    panel.settle_shown(MAX_ORDER, "1");
    panel.settle_shown(MAX_REFLECTIONS, "16");
    panel.settle_shown(MAX_DISTANCE, "100");
    panel.settle_shown(LEVEL, "0");

    panel.type_into(MAX_ORDER, "3");
    panel.click(SAVE);
    panel.settle_shown(STATUS, "Saved");
    let saved = panel.settings_on_disk();

    panel.click(CLOSE);
    panel.click(OPEN);
    panel.settle_shown(MAX_ORDER, "3");
    assert_eq!(
        panel.settings_on_disk(),
        saved,
        "opening does not start over"
    );
    panel.stop();
}

#[test]
fn the_settings_round_trip_through_their_panel() {
    let _turn = managed_session_turn();
    let mut panel = Panel::reflections();

    panel.click(ENABLED);
    panel.settle_shown(ENABLED, "On");
    panel.type_into(MAX_ORDER, "2");
    panel.type_into(MAX_REFLECTIONS, "8");
    panel.type_into(MAX_DISTANCE, "12.5");
    panel.type_into(LEVEL, "-6.1");
    panel.settle_shown(STATUS, "Unsaved changes");
    panel.click(SAVE);
    panel.settle_shown(STATUS, "Saved");

    let saved = panel.settings_on_disk();
    let document: toml_edit::DocumentMut = saved.parse().unwrap();
    assert_eq!(
        document["type"].as_str(),
        Some("acacia.audio.audioreflectsettings")
    );
    assert_eq!(document["enabled"].as_bool(), Some(true));
    assert_eq!(document["max_order"].as_integer(), Some(2));
    assert_eq!(document["max_reflections"].as_integer(), Some(8));
    assert_eq!(document["max_distance"].as_float(), Some(12.5));
    assert_eq!(
        document["level_db"].as_float(),
        Some(-6.1),
        "typed decimals stay"
    );

    panel.click(RELOAD);
    panel.settle_shown(ENABLED, "On");
    panel.settle_shown(MAX_ORDER, "2");
    panel.settle_shown(MAX_DISTANCE, "12.5");
    panel.settle_shown(LEVEL, "-6.1");

    panel.click(UNDO);
    panel.settle_shown(LEVEL, "0");
    panel.click(REDO);
    panel.settle_shown(LEVEL, "-6.1");
    panel.stop();
}

#[test]
fn the_panel_holds_the_settings_to_the_runtimes_limits() {
    let _turn = managed_session_turn();
    let mut panel = Panel::reflections();

    panel.type_into(MAX_ORDER, "two");
    panel.settle_diagnostic("'two' is not a value this field can hold");

    panel.type_into(MAX_ORDER, "9");
    panel.click(SAVE);
    panel.settle_diagnostic("max_order");
    assert_eq!(
        panel.settings_on_disk(),
        TEMPLATE,
        "a refused save leaves the file"
    );
    assert!(panel.editor.shown(DIAGNOSTICS).contains("max_order"));

    panel.type_into(MAX_ORDER, "4");
    panel.click(SAVE);
    panel.settle_shown(STATUS, "Saved");
    panel.stop();
}

#[test]
fn opening_the_asset_comes_to_this_window() {
    let _turn = managed_session_turn();
    let mut panel = Panel::reflections();
    panel.click(CLOSE);
    let opened = panel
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
                .find(|asset| asset.path == PATH)
                .cloned()
                .ok_or_else(|| format!("no asset at {PATH}"))?;
            services.open_asset_in_extension_window(&asset)
        })
        .unwrap();
    assert_eq!(opened, Ok(true));
    panel.settle_reflections();
    panel.settle_shown(MAX_ORDER, "1");
    panel.stop();
}
