//! Concurrency settings through the event document in the running editor.

use super::*;

const GROUPS: &str = "sync-concurrency-groups";
const MAX_INSTANCES: &str = "sync-concurrency-max-instances";
const PRIORITY: &str = "sync-concurrency-priority";
const STEALING: &str = "sync-concurrency-stealing";
const SET: &str = "sync-concurrency-set";
const KNOWN: &str = "sync-concurrency-known";
const PROBLEMS: &str = "sync-concurrency-problems";

/// Another event of the fixture's name, with its own limit and a group.
const TWIN_PATH: &str = "assets/audio/footstep_twin.acaciadata";
const TWIN: &str = "type = \"acacia.audio.audioevent\"\nname = \"footstep\"\nbus = \"Master\"\nconcurrency = [\"Music\"]\npriority = 128\nmax_instances = 9\nstealing = \"oldest\"\n\n[instrument]\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n";

fn set(document: &mut EventDocument, fields: &[(&str, &str)]) {
    for (id, text) in fields {
        document.type_into(id, text);
    }
    document.click(SET);
}

#[test]
fn concurrency_settings_round_trip_and_their_conflicts_show() {
    let _turn = managed_session_turn();
    let mut document = EventDocument::open_with(|session| {
        let (result, _) = session.write_asset_bytes(TWIN_PATH, TWIN.as_bytes(), "Add twin");
        assert!(result.is_success(), "{result:?}");
    });
    document.show_panel("Concurrency");

    // What the document holds, and the event across the project that conflicts.
    document.settle_shown(STEALING, "none");
    assert_eq!(document.shown(MAX_INSTANCES), "4");
    assert_eq!(document.shown(PRIORITY), "128");
    document.settle_shown(KNOWN, "Music: footstep");
    document.settle_shown(
        PROBLEMS,
        "footstep_twin.acaciadata is also named 'footstep'",
    );
    document.settle_shown(PROBLEMS, "a limit of 9 and oldest stealing");
    let opened = document.disk();

    // What the runtime refuses never reaches the file.
    for (fields, reason) in [
        ([(MAX_INSTANCES, "0"), (GROUPS, "")], "max_instances"),
        (
            [(MAX_INSTANCES, "300"), (GROUPS, "")],
            "'300' is not a whole number",
        ),
        (
            [(MAX_INSTANCES, "4"), (GROUPS, "music\nmusic")],
            "duplicate",
        ),
    ] {
        set(&mut document, &fields);
        document.settle_diagnostic(reason);
        assert_eq!(document.disk(), opened, "{reason}");
    }
    set(&mut document, &[(GROUPS, ""), (STEALING, "newest")]);
    document.settle_diagnostic("'newest' is not a stealing mode");
    assert_eq!(document.disk(), opened);

    // Every setting reaches the file, keeping what the panel does not model.
    set(
        &mut document,
        &[
            (GROUPS, "music\nvoices"),
            (MAX_INSTANCES, "2"),
            (PRIORITY, "200"),
            (STEALING, "quietest"),
        ],
    );
    document.settle_shown(KNOWN, "voices: footstep");
    let edited = document.disk();
    assert!(edited.contains("# Footsteps on every surface."), "{edited}");
    assert!(edited.contains("project://assets/step.wav"), "{edited}");
    assert!(
        edited.contains("\"music\"") && edited.contains("\"voices\""),
        "{edited}"
    );
    assert!(edited.contains("max_instances = 2"), "{edited}");
    assert!(edited.contains("priority = 200"), "{edited}");
    assert!(edited.contains("stealing = \"quietest\""), "{edited}");
    assert_eq!(document.undo_label(), "Set Concurrency");

    // A group the mixer declares nothing for refuses to play.
    document.settle_shown(PROBLEMS, "'voices' has no settings");

    // A group that only looks like one elsewhere is another group.
    document.settle_shown(PROBLEMS, "joins 'Music', which looks like 'music'");

    // One undo step, and undo refreshes the panel.
    document.click(UNDO);
    document.settle_disk(&opened);
    document.settle_shown(MAX_INSTANCES, "4");
    document.settle_absent(KNOWN, "voices");
    document.click(REDO);
    document.settle_disk(&edited);
    document.settle_shown(STEALING, "quietest");

    // Settings that agree with the other event no longer conflict.
    set(
        &mut document,
        &[
            (GROUPS, "Music"),
            (MAX_INSTANCES, "9"),
            (STEALING, "oldest"),
        ],
    );
    document.settle_absent(PROBLEMS, "also named");
    document.settle_absent(PROBLEMS, "looks like");
    document.settle_shown(KNOWN, "Music: footstep");
    document.stop();
}
