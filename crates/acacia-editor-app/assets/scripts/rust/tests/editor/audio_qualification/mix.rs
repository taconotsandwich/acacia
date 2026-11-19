//! The mix: an effect put on Music in the mixer's rack, heard on the imported
//! sound at what the rack says it is set to.

use super::*;

const MIXER_WINDOW: &str = "acacia-audio.mixer";
const CHAIN: &str = "mixer-rack-chain";
const GAIN_DB: &str = "-6.0206";

/// The decibels the chain's row says its gain is set to.
fn shown_gain_db(chain: &str) -> f32 {
    let (_, value) = chain
        .split_once("gain_db = ")
        .unwrap_or_else(|| panic!("no gain in {chain:?}"));
    let end = value
        .find(|letter: char| !matches!(letter, '-' | '.' | '0'..='9'))
        .unwrap_or(value.len());
    value[..end].parse().unwrap()
}

pub(super) fn effect_on_music(flow: &mut Flow) {
    flow.visit(MIXER_WINDOW, "mixer-buses");
    let editor = &mut flow.editor;
    editor.settle("the mixer presents its buses", |editor| {
        editor.shown("mixer-buses").contains("Music")
    });
    editor.open_panel(CHAIN);
    editor.type_into("mixer-rack-bus", "Music");
    editor.settle("the rack shows Music, bare", |editor| {
        editor.shown(CHAIN) == "No effects."
    });
    editor.type_into("mixer-rack-kind", "Gain");
    editor.click("mixer-rack-add");
    editor.settle("the rack holds the effect", |editor| {
        editor.shown(CHAIN).contains(": Gain")
    });
    editor.type_into("mixer-rack-index", "0");
    editor.type_into("mixer-rack-parameter", "gain_db");
    editor.type_into("mixer-rack-value", GAIN_DB);
    editor.click("mixer-rack-set");
    editor.settle("the rack shows the gain", |editor| {
        editor.shown(CHAIN).contains("gain_db = -6.02")
    });
    let shown = 10f32.powf(shown_gain_db(&editor.shown(CHAIN)) / 20.0);
    assert_near(shown, EFFECT, "the gain the rack shows");

    let (mut stage, _) = flow.stage();
    play_on(&mut stage, "tone", "Music");
    assert_near(stage.rest(REST), LEVEL * shown, "the sound on Music");

    let (mut stage, _) = flow.stage();
    play_on(&mut stage, "tone", "Master");
    assert_near(stage.rest(REST), LEVEL, "the sound beside Music");
}
