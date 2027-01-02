//! What the panel saved, on the output of the engine that plays it.

use acacia_audio::engine::AudioBanksInternal as _;
use acacia_audio::engine::RawId as _;
use std::sync::Arc;

use acacia_audio::{Audio, AudioBankAsset, engine::AudioState};
use acacia_script_host::editor::AssetId;

use super::super::super::playlist::{INTO, LOOPS, UP, WRAP};
use super::super::{Stage, event_playing, parse};
use super::Author;

/// A segment event in the stage's bank playing a ramp of `frames`, and its
/// reference.
fn segment_event(stage: &Stage, name: &str, frames: u32) -> String {
    let clip = stage.ramp(&format!("{name}-clip"), frames);
    let bank = stage.bank;
    AudioState::of(&stage.app.world.resource::<Audio>())
        .banks()
        .insert(
            bank,
            name,
            AudioBankAsset::Event(AssetId::new(), Arc::new(parse(&event_playing(&clip)).into())),
        )
        .unwrap();
    format!("bank:{}/{name}", bank.raw())
}

/// Each unbroken run of a clip: the frame it began on, and how long it played.
fn runs(heard: &[u32]) -> Vec<(u32, usize)> {
    heard
        .chunk_by(|before, after| *after == *before + 1)
        .filter(|run| run.len() > 1)
        .map(|run| (run[0], run.len()))
        .collect()
}

const A: u32 = 4_800;
const B: u32 = 6_000;
const C: u32 = 7_200;

fn stage_of_three() -> (Stage, Author) {
    let stage = Stage::new();
    let mut author = Author::new();
    for (name, frames) in [("a", A), ("b", B), ("c", C)] {
        author.add(&segment_event(&stage, name, frames));
    }
    (stage, author)
}

#[test]
fn the_order_saved_through_the_panel_is_the_order_that_plays() {
    let (mut stage, mut author) = stage_of_three();
    assert_eq!(author.selected, [2]);
    author.press(UP, "");

    stage.play(&author.text);
    stage.render((A + B + C + A) as usize);
    assert_eq!(runs(&stage.heard), [(0, A as usize), (0, C as usize), (0, B as usize)]);
}

#[test]
fn a_group_nested_through_the_panel_plays_its_passes() {
    let (mut stage, mut author) = stage_of_three();
    author.press(UP, "");
    author.press(WRAP, "");
    author.select(&[2]);
    author.press(INTO, "");
    author.select(&[1]);
    author.type_into(LOOPS, "2");

    stage.play(&author.text);
    stage.render((A + 2 * (B + C) + A) as usize);
    assert_eq!(
        runs(&stage.heard),
        [
            (0, A as usize),
            (0, C as usize),
            (0, B as usize),
            (0, C as usize),
            (0, B as usize),
        ]
    );
}
