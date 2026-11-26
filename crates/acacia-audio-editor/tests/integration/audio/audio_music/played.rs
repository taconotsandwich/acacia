//! What the segment, stinger and timeline panels saved, typed here and played in a
//! real engine. The only change to the file is its references, to the same events
//! and clips in a bank, each a ramp, so the output says which frame played when.

use super::stage::Stage;
use crate::audio_documents::{AUDIO_WINDOW, Documents, EVENT_PATH};
use crate::managed_session_turn;

const SAVE: &str = "audio-doc-save";
const CLOSE: &str = "audio-doc-close";
const STATUS: &str = "audio-doc-status";
const STEP: &str = "project://assets/step.wav";
const MARKERS: &str = "timeline-markers";
const REGIONS: &str = "timeline-regions";
const LOOP: &str = "timeline-loop";
const ACTIONS: &str = "timeline-actions";
const TRANSITIONS: &str = "transition-rows";
const STINGERS: &str = "stinger-rows";
const ENTRY: &str = "segment-entry";
const EXIT: &str = "segment-exit";
const BPM: &str = "segment-bpm";
const BEATS_PER_BAR: &str = "segment-beats-per-bar";
const GRID_ON: &str = "segment-grid-on";
const GRID: &str = "segment-grid";

const OTHER_PATH: &str = "assets/audio/other.acaciadata";
const OTHER: &str = "project://assets/audio/other.acaciadata";
const OTHER_TEXT: &str = "# Another piece.\ntype = \"acacia.audio.audioevent\"\nname = \"other\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n[instrument]\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n";
const SEEDED_CUE: &str = "# A cue to set.\ntype = \"acacia.audio.audioevent\"\nname = \"cued\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n[[parameters]]\nname = \"cue\"\nflags = \"GLOBAL\"\n\n[parameters.kind]\ntype = \"continuous\"\nmin = 0.0\nmax = 10.0\ndefault = 0.0\n\n[instrument]\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n";

const CLIP_FRAMES: u32 = 32_000;
/// Where a trigger comes from: a tenth of a second in.
const LEAD: usize = 4_800;

fn with_other() -> Documents {
    Documents::package_window(AUDIO_WINDOW, |session| {
        let (result, _) = session.write_asset_bytes(OTHER_PATH, OTHER_TEXT.as_bytes(), "Add other");
        assert!(result.is_success(), "{result:?}");
    })
}

/// Turn the open document's local grid on, once the panel presents the document:
/// a click before that lands on a panel with nothing to change.
fn start_grid(editor: &mut Documents) {
    editor.open_panel(ENTRY);
    editor.settle("the panel presents the document", |editor| {
        !editor.shown(GRID).is_empty()
    });
    editor.click(GRID_ON);
    editor.settle_status("Unsaved changes");
}

fn save(editor: &mut Documents, path: &str) -> String {
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    editor.disk(path)
}

#[test]
fn a_loop_markers_and_actions_typed_here_play_where_their_rows_say() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.write_outside(EVENT_PATH, SEEDED_CUE);
    editor.open_asset(EVENT_PATH);
    editor.open_panel(MARKERS);
    editor.type_into(MARKERS, "0.15 mid");
    editor.settle_status("Unsaved changes");
    editor.type_into(LOOP, "0.1..0.2 groove");
    editor.type_into(ACTIONS, "0.12 global cue=1\n0.18 global cue=2");
    let saved = save(&mut editor, EVENT_PATH);
    assert!(saved.starts_with("# A cue to set.\n"), "{saved}");

    let mut stage = Stage::new();
    let clip = stage.clip("segment", CLIP_FRAMES);
    stage.play(&saved.replace(STEP, &clip));

    // The loop runs from 4800 to 9600, and each action fires each time past it.
    stage.render(10_000);
    assert_eq!(stage.events().global_parameter("cue"), Some(2.0));
    stage.render(1_000);
    assert_eq!(stage.events().global_parameter("cue"), Some(1.0));
    stage.render(9_000);
    assert_eq!(stage.heard[9_599], 9_599);
    assert_eq!(stage.heard[9_600], 4_800);
    assert_eq!(stage.heard[14_399], 9_599);
    assert_eq!(stage.heard[14_400], 4_800);
    assert_eq!(stage.markers, [(0, 7_200), (0, 12_000), (0, 16_800)]);
    editor.stop();
}

#[test]
fn a_transition_typed_here_goes_at_its_line_and_only_from_its_region() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.open_asset(EVENT_PATH);
    editor.open_panel(MARKERS);
    editor.type_into(MARKERS, "0.6 chorus\n0.1 intro");
    editor.settle_status("Unsaved changes");
    editor.type_into(REGIONS, "0..0.25 verse");
    editor.open_panel(TRANSITIONS);
    editor.type_into(
        TRANSITIONS,
        "to-chorus -> marker chorus, at=next_bar, from=verse, fade=0",
    );
    let saved = save(&mut editor, EVENT_PATH);

    let staged = |stage: &mut Stage| {
        stage.set_bpm(480.0);
        let clip = stage.clip("segment", CLIP_FRAMES);
        stage.play(&saved.replace(STEP, &clip))
    };
    // Inside its region: on the next bar of the shared clock, and the marker there
    // keeps the index it was typed with.
    let mut stage = Stage::new();
    let id = staged(&mut stage);
    stage.render(LEAD);
    stage
        .events()
        .trigger_transition(id, "to-chorus", None)
        .unwrap();
    stage.update();
    let status = stage.events().transition_status(id).unwrap().unwrap();
    assert_eq!(status.start_sample, Some(24_000));
    stage.render(24_064 - LEAD);
    assert_eq!(stage.heard[23_999], 23_999);
    assert_eq!(stage.first_jump(0), (24_000, 28_800));
    assert_eq!(stage.markers[0], (1, LEAD as u64));

    // Past its region, the same row is refused.
    let mut stage = Stage::new();
    let id = staged(&mut stage);
    stage.render(13_000);
    assert!(
        stage
            .events()
            .trigger_transition(id, "to-chorus", None)
            .is_err()
    );
    editor.stop();
}

#[test]
fn stingers_typed_here_land_on_their_sync_and_keep_their_quiet_time() {
    const HIT_FRAMES: usize = 3_000;
    const MUSIC_FRAMES: u32 = 32_700;
    /// Past the first beat line, before the next.
    const POST: usize = 1_024;

    let _turn = managed_session_turn();
    let mut editor = with_other();
    editor.open_asset(EVENT_PATH);
    editor.open_panel(MARKERS);
    editor.type_into(MARKERS, "0.25 drop");
    editor.settle_status("Unsaved changes");
    editor.open_panel(STINGERS);
    editor.type_into(
        STINGERS,
        &format!(
            "hit -> {OTHER}, sync=next_beat, dont_repeat=0.25\nriser -> {OTHER}, sync=next_cue drop"
        ),
    );
    let saved = save(&mut editor, EVENT_PATH);

    let staged = || {
        let mut stage = Stage::new();
        stage.set_bpm(480.0);
        let music = stage.clip("music", MUSIC_FRAMES);
        let hit_clip = stage.clip("hit-clip", HIT_FRAMES as u32);
        let hit = stage.event("hit", &OTHER_TEXT.replace(STEP, &hit_clip));
        let playable = saved.replace(STEP, &music).replace(OTHER, &hit);
        let id = stage.play(&playable);
        stage.render(POST);
        (stage, id)
    };
    let assert_layered = |stage: &Stage, starts: &[usize]| {
        for (sample, heard) in stage.heard.iter().enumerate() {
            let layered: usize = starts
                .iter()
                .filter(|start| (**start..**start + HIT_FRAMES).contains(&sample))
                .map(|start| sample - start)
                .sum();
            assert_eq!(*heard as usize, sample + layered, "at sample {sample}");
        }
    };

    // On the beats of 6000 samples: the second post falls in the quarter second of
    // quiet after the first, and the third lands exactly where it ends.
    let (mut stage, id) = staged();
    for (until, last_start) in [(7_168, 6_000), (13_056, 6_000), (21_504, 18_000)] {
        stage.events().post_trigger(id, "hit").unwrap();
        stage.update();
        stage.render(until - stage.heard.len());
        let status = stage.events().trigger_status(id, "hit").unwrap();
        assert_eq!(status.last_start_sample, Some(last_start), "by {until}");
        assert_eq!(status.error, None, "by {until}");
        assert!(!status.pending, "by {until}");
    }
    assert_layered(&stage, &[6_000, 18_000]);

    // The marker it names, typed on another panel.
    let (mut stage, id) = staged();
    stage.events().post_trigger(id, "riser").unwrap();
    stage.update();
    stage.render(12_000 + HIT_FRAMES + 512 - POST);
    let status = stage.events().trigger_status(id, "riser").unwrap();
    assert_eq!(status.last_start_sample, Some(12_000));
    assert_layered(&stage, &[12_000]);
    editor.stop();
}

#[test]
fn cues_and_grids_typed_here_hand_over_on_the_samples_they_name() {
    let _turn = managed_session_turn();
    let mut editor = with_other();

    // The piece that comes next is entered on its second beat at 480: 6000 samples.
    editor.open_asset(OTHER_PATH);
    start_grid(&mut editor);
    editor.type_into(BPM, "480");
    editor.settle("the grid reads its bar", |editor| {
        editor.shown(GRID).contains("a bar 0.5000 s")
    });
    editor.type_into(ENTRY, "beat 2");
    let other = save(&mut editor, OTHER_PATH);
    assert!(other.contains("entry_seconds = 0.125"), "{other}");
    editor.click(CLOSE);
    editor.settle("the document closes", |editor| {
        editor.shown(STATUS).is_empty()
    });

    // This one is left at its second bar of two beats at 240: 24000 samples, and
    // its beats are 12000 samples where the shared clock's are 24000.
    editor.open_asset(EVENT_PATH);
    start_grid(&mut editor);
    editor.type_into(BPM, "240");
    editor.type_into(BEATS_PER_BAR, "2");
    editor.settle("the grid reads its bar", |editor| {
        editor.shown(GRID).contains("a bar 0.5000 s")
    });
    editor.type_into(EXIT, "bar 2");
    editor.open_panel(MARKERS);
    editor.type_into(MARKERS, "0.02 out");
    editor.open_panel(TRANSITIONS);
    editor.type_into(
        TRANSITIONS,
        &format!("to-other -> event {OTHER}, sync=exit_cue, fade=0\nto-out -> marker out, at=next_beat, fade=0"),
    );
    let saved = save(&mut editor, EVENT_PATH);
    assert!(saved.contains("exit_seconds = 0.5"), "{saved}");

    let staged = || {
        let stage = Stage::new();
        let clip = stage.clip("segment", CLIP_FRAMES);
        let next = stage.event("other", &other.replace(STEP, &clip));
        let playable = saved.replace(STEP, &clip).replace(OTHER, &next);
        (stage, playable)
    };

    let (mut stage, playable) = staged();
    let id = stage.play(&playable);
    stage.render(LEAD);
    stage
        .events()
        .trigger_transition(id, "to-other", None)
        .unwrap();
    stage.update();
    let status = stage.events().transition_status(id).unwrap().unwrap();
    assert_eq!(status.start_sample, Some(24_000));
    stage.render(24_064 - LEAD);
    assert_eq!(stage.heard[23_999], 23_999);
    assert_eq!(stage.first_jump(0), (24_000, 6_000));

    let (mut stage, playable) = staged();
    let id = stage.play(&playable);
    stage.render(LEAD);
    stage
        .events()
        .trigger_transition(id, "to-out", None)
        .unwrap();
    stage.update();
    stage.render(12_064 - LEAD);
    assert_eq!(stage.first_jump(0), (12_000, 960));
    editor.stop();
}
