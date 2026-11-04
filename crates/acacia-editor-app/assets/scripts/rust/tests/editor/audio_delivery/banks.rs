//! The banks window over a project's content groups.

use super::*;
use crate::audio_documents::{EVENT_PATH, MATERIAL_PATH};

const WINDOW: &str = "acacia-audio.banks";
const STATUS: &str = "banks-status";
const REFRESH: &str = "banks-refresh";
const GROUPS: &str = "banks-groups";
const MISSING: &str = "banks-missing";
const GROUP: &str = "banks-group";
const CLOSURE: &str = "banks-closure";
const LOAD: &str = "banks-load";
const RETAIN: &str = "banks-retain";
const RELEASE: &str = "banks-release";
const UNLOAD: &str = "banks-unload";
const BYTES: &str = "banks-bytes";
const SET_LIMIT: &str = "banks-set-limit";
const RESIDENCY: &str = "banks-residency";
const MEMORY: &str = "banks-memory";
const FAILURES: &str = "banks-failures";
const LIVE: &str = "banks-live";
/// An id no asset of the project has.
const GONE: &str = "00000000-0000-4000-8000-000000000001";

fn settle_on(editor: &mut Documents, id: &'static str, text: &str) {
    editor.settle(&format!("{id} shows {text:?}"), |editor| {
        editor.shown(id) == text
    });
}

fn settle_in(editor: &mut Documents, id: &'static str, part: &str) {
    editor.settle(&format!("{id} names {part:?}"), |editor| {
        editor.shown(id).contains(part)
    });
}

/// `forest` holds the footstep event and through it the clip. `town` labels
/// the same clip directly, a material, and an asset nothing imported.
fn write_groups(editor: &Documents) {
    let event = asset_id(editor, EVENT_PATH);
    let clip = asset_id(editor, "assets/step.wav");
    let material = asset_id(editor, MATERIAL_PATH);
    let path = editor.project.path().join("acacia.toml");
    let manifest = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        path,
        format!(
            "{manifest}\n[assets.content_groups.forest]\nlabels = [\"walking\"]\nalways_loaded = true\n\n\
             [assets.content_groups.town]\nlabels = [\"town\"]\n\n\
             [assets.labels]\nwalking = [\"{event}\"]\ntown = [\"{clip}\", \"{material}\", \"{GONE}\"]\n"
        ),
    )
    .unwrap();
}

#[test]
fn the_banks_window_counts_shared_assets_and_respects_references() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(WINDOW, |_| {});
    settle_on(
        &mut editor,
        GROUPS,
        "The project declares no content groups.",
    );
    settle_on(&mut editor, LIVE, "No game is playing.");

    write_groups(&editor);
    click(&mut editor, REFRESH);
    settle_on(
        &mut editor,
        GROUPS,
        "forest: 2 assets, 1 shared, always loaded\n\
         town: 2 assets, 1 shared\n\
         Total: 3 assets, 1 shared",
    );
    settle_on(
        &mut editor,
        MISSING,
        &format!("town: a label names {GONE}, which the project does not hold"),
    );

    type_into(&mut editor, GROUP, "forest");
    settle_on(
        &mut editor,
        CLOSURE,
        "assets/audio/footstep.acaciadata\nassets/step.wav (shared with town)",
    );

    // The clip is 64 mono frames, and sharing it costs nothing more.
    click(&mut editor, LOAD);
    settle_on(&mut editor, RESIDENCY, "forest: 1 assets, pinned");
    settle_in(
        &mut editor,
        MEMORY,
        "Resident 256 B (PCM 256 B, encoded 0 B)",
    );
    type_into(&mut editor, GROUP, "town");
    click(&mut editor, LOAD);
    settle_on(
        &mut editor,
        RESIDENCY,
        "forest: 1 assets, pinned\ntown: 1 assets, pinned",
    );
    settle_in(
        &mut editor,
        MEMORY,
        "Resident 256 B (PCM 256 B, encoded 0 B)",
    );
    settle_on(&mut editor, FAILURES, &format!("town: {GONE} is missing"));

    // An unload waits for the reference on the group.
    click(&mut editor, RETAIN);
    click(&mut editor, UNLOAD);
    settle_on(
        &mut editor,
        RESIDENCY,
        "forest: 1 assets, pinned\ntown: 1 assets, pinned, 1 references, unloading",
    );
    click(&mut editor, RETAIN);
    settle_in(&mut editor, STATUS, "unload is pending");
    click(&mut editor, RELEASE);
    settle_on(&mut editor, RESIDENCY, "forest: 1 assets, pinned");
    settle_on(&mut editor, FAILURES, "");
    settle_in(&mut editor, MEMORY, "Resident 256 B");

    // The last group holding the clip takes it with it.
    type_into(&mut editor, GROUP, "forest");
    click(&mut editor, UNLOAD);
    settle_on(&mut editor, RESIDENCY, "");
    settle_in(&mut editor, MEMORY, "Resident 0 B");

    // A clip that does not fit the budget shows, and the count stays.
    type_into(&mut editor, BYTES, "100");
    click(&mut editor, SET_LIMIT);
    settle_in(&mut editor, MEMORY, "limit 100 B");
    click(&mut editor, LOAD);
    settle_in(&mut editor, FAILURES, "forest: step");
    settle_in(&mut editor, FAILURES, "memory budget");
    settle_on(&mut editor, RESIDENCY, "forest: 0 assets, pinned");
    settle_in(&mut editor, MEMORY, "1 rejected");

    type_into(&mut editor, BYTES, "many");
    click(&mut editor, SET_LIMIT);
    settle_in(&mut editor, STATUS, "not a number of bytes");
    editor.stop();
}
