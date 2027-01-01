//! The Game Syncs window over a project's documents in the running editor.

use super::*;
use acacia_core::Entity;
use acacia_ui_api::UIScrollAlignment;
use acacia_ui_mount::{presentation_element_rect, presentation_hit_test_window, try_presentation_scroll_into_view};

const STATE_GROUP_PATH: &str = "assets/audio/combat.acaciadata";

const WINDOW: &str = "acacia-audio.sync.game-syncs";
const KIND: &str = "sync-manager-kind";
const SEARCH: &str = "sync-manager-search";
pub(super) const NAME: &str = "sync-manager-name";
const VALUE: &str = "sync-manager-value";
const NEW_NAME: &str = "sync-manager-new-name";
pub(super) const SCOPE: &str = "sync-manager-scope";
const RENAME: &str = "sync-manager-rename";
pub(super) const SET_SCOPE: &str = "sync-manager-set-scope";
const UNDO_STEP: &str = "sync-manager-undo";
const REDO_STEP: &str = "sync-manager-redo";
pub(super) const LIST: &str = "sync-manager-list";
const USES: &str = "sync-manager-uses";
const PROBLEMS: &str = "sync-manager-problems";
const LISTS: &str = "sync-manager-lists";
pub(super) const STATUS: &str = "sync-manager-status";

const HEADER: &str =
    "type = \"acacia.audio.audioevent\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n";
const STEP: &str = "\n[instrument]\n# The step itself.\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n";
const CURVE: &str = "target = \"volume\"\npoints = [[0.0, 0.0], [1.0, 1.0]]\n";
const STOPPED: &str = "kind = { type = \"continuous\", min = 0.0, max = 1.0, default = 0.0 }\n";
const WIDER: &str = "kind = { type = \"continuous\", min = 0.0, max = 2.0, default = 0.0 }\n";

const RUNNER_PATH: &str = "assets/audio/runner.acaciadata";
const WALKER_PATH: &str = "assets/audio/walker.acaciadata";
const GROUND_PATH: &str = "assets/audio/ground.acaciadata";
const RIVAL_PATH: &str = "assets/audio/rival.acaciadata";

fn runner() -> String {
    format!(
        "# Runs on every surface.\nname = \"runner\"\n{HEADER}{STEP}\n[[parameters]]\nname = \"speed\"\nflags = \"GLOBAL\"\n{STOPPED}\n[[automation]]\nparameter = \"speed\"\n{CURVE}\n[[timeline.stingers.entries]]\ntrigger = \"hit\"\nevent = \"project://assets/audio/footstep.acaciadata\"\n"
    )
}

fn walker() -> String {
    format!(
        "name = \"walker\"\n{HEADER}{STEP}\n[[parameters]]\nname = \"speed\"\nflags = \"GLOBAL\"\n{STOPPED}\n[[parameters]]\nname = \"load\"\n{STOPPED}\n[[parameters]]\nname = \"clash\"\nflags = \"GLOBAL\"\n{STOPPED}\n[[automation]]\nparameter = \"speed\"\n{CURVE}"
    )
}

fn rival() -> String {
    format!(
        "name = \"rival\"\n{HEADER}{STEP}\n[[parameters]]\nname = \"load\"\n{WIDER}\n[[parameters]]\nname = \"clash\"\nflags = \"GLOBAL\"\n{WIDER}"
    )
}

fn ground() -> String {
    format!(
        "name = \"ground\"\n{HEADER}\n[instrument]\ntype = \"switch\"\nparameter = \"surface\"\n\n[[instrument.cases]]\nlabel = \"grass\"\nevent = \"project://assets/audio/footstep.acaciadata\"\n\n[[instrument.cases]]\nlabel = \"wood\"\nevent = \"project://assets/audio/footstep.acaciadata\"\n\n[[parameters]]\nname = \"surface\"\nkind = {{ type = \"labeled\", labels = [\"grass\", \"wood\"], default = 0 }}\n"
    )
}

pub(super) fn open(documents: Vec<(&'static str, String)>) -> EventDocument {
    EventDocument {
        editor: Documents::package_window(WINDOW, move |session| {
            for (path, text) in &documents {
                let (result, _) = session.write_asset_bytes(path, text.as_bytes(), "Add document");
                assert!(result.is_success(), "{path}: {result:?}");
            }
        }),
    }
}

pub(super) fn file(manager: &EventDocument, path: &str) -> String {
    std::fs::read_to_string(manager.editor.project.path().join(path)).unwrap()
}

/// Wait for the status, then require each file to hold exactly its text.
fn settle_files(manager: &mut EventDocument, status: &str, files: &[(&str, &str)]) {
    manager.settle_shown(STATUS, status);
    for (path, text) in files {
        assert_eq!(file(manager, path), *text, "{path}");
    }
}

/// Require the file to quote each name that many times. A changed array comes back
/// from the document merge in another form, so a changed file is compared by name.
fn assert_quotes(manager: &EventDocument, path: &str, names: &[(&str, usize)]) {
    let text = file(manager, path);
    for (name, times) in names {
        let found = text.matches(&format!("\"{name}\"")).count();
        assert_eq!(found, *times, "{name} in {path}: {text}");
    }
}

pub(super) fn rename(manager: &mut EventDocument, name: &str, value: &str, new_name: &str) {
    manager.type_into(NAME, name);
    manager.type_into(VALUE, value);
    manager.type_into(NEW_NAME, new_name);
    manager.click(RENAME);
}

#[test]
fn a_rename_reaches_every_document_and_undoes_as_one_step() {
    let _turn = managed_session_turn();
    let (runner, walker, rival, ground) = (runner(), walker(), rival(), ground());
    let mut manager = open(vec![
        (RUNNER_PATH, runner.clone()),
        (WALKER_PATH, walker.clone()),
        (RIVAL_PATH, rival.clone()),
        (GROUND_PATH, ground.clone()),
    ]);

    // Every kind, with its scope, values and uses.
    manager.settle_shown(LIST, "rtpc speed (global), 4 uses");
    for line in [
        "rtpc load (instance), 2 uses",
        "rtpc Distance (built-in), 0 uses",
        "switch surface (instance): grass, wood, 2 uses",
        "state combat: calm, alert, 1 use",
        "trigger hit, 1 use",
    ] {
        manager.settle_shown(LIST, line);
    }
    // What the engine would refuse, across documents.
    manager.settle_shown(PROBLEMS, "declare 'clash' differently");
    manager.settle_shown(PROBLEMS, "conflicting global parameter definitions");

    // Narrowed by kind, and searched by name and by document.
    manager.type_into(KIND, "trigger");
    manager.settle_absent(LIST, "rtpc speed");
    manager.settle_shown(LIST, "trigger hit");
    manager.type_into(KIND, "all");
    manager.settle_shown(LIST, "rtpc speed");
    manager.type_into(SEARCH, "ground");
    manager.settle_absent(LIST, "rtpc speed");
    manager.settle_shown(LIST, "switch surface");
    manager.type_into(SEARCH, "");
    manager.settle_shown(LIST, "rtpc speed");

    // Where it is used, in every document.
    manager.type_into(NAME, "speed");
    manager.settle_shown(USES, "assets/audio/runner.acaciadata: parameters[0].name");
    manager.settle_shown(USES, "assets/audio/runner.acaciadata: automation[0].parameter");
    manager.settle_shown(USES, "assets/audio/walker.acaciadata: parameters[0].name");
    manager.settle_shown(USES, "assets/audio/walker.acaciadata: automation[0].parameter");

    // What would merge two names or touch a built-in reaches no file.
    let opened = [(RUNNER_PATH, runner.as_str()), (WALKER_PATH, walker.as_str())];
    rename(&mut manager, "speed", "", "surface");
    settle_files(&mut manager, "already names a parameter", &opened);
    rename(&mut manager, "speed", "", "Distance");
    settle_files(&mut manager, "is a built-in parameter", &opened);
    rename(&mut manager, "Distance", "", "gap");
    settle_files(&mut manager, "is a built-in parameter", &opened);

    // The rename reaches both documents and changes nothing else in them.
    rename(&mut manager, "speed", "", "pace");
    settle_files(
        &mut manager,
        "Renamed 'speed' to 'pace' in 2 documents.",
        &[(RIVAL_PATH, rival.as_str()), (GROUND_PATH, ground.as_str())],
    );
    assert_quotes(&manager, RUNNER_PATH, &[("speed", 0), ("pace", 2)]);
    assert_quotes(
        &manager,
        WALKER_PATH,
        &[("speed", 0), ("pace", 2), ("load", 1), ("clash", 1)],
    );
    let renamed_runner = file(&manager, RUNNER_PATH);
    let renamed_walker = file(&manager, WALKER_PATH);
    assert!(renamed_runner.starts_with("# Runs on every surface.\n"));
    assert!(renamed_runner.contains("# The step itself.\n"));
    assert_eq!(manager.undo_label(), "Rename speed to pace");
    manager.settle_shown(LIST, "rtpc pace (global), 4 uses");
    manager.settle_absent(LIST, "rtpc speed");
    assert_eq!(manager.shown(NAME), "pace");
    assert_eq!(manager.shown(NEW_NAME), "");
    manager.settle_shown(USES, "assets/audio/walker.acaciadata: automation[0].parameter");

    // One undo step brings back every byte of both, and one redo returns them.
    manager.click(UNDO_STEP);
    manager.settle_shown(LIST, "rtpc speed (global), 4 uses");
    settle_files(
        &mut manager,
        "Undone.",
        &[(RUNNER_PATH, runner.as_str()), (WALKER_PATH, walker.as_str())],
    );
    manager.click(REDO_STEP);
    manager.settle_shown(LIST, "rtpc pace (global), 4 uses");
    settle_files(
        &mut manager,
        "Redone.",
        &[
            (RUNNER_PATH, renamed_runner.as_str()),
            (WALKER_PATH, renamed_walker.as_str()),
        ],
    );

    // A label follows into the declaration and the switch.
    rename(&mut manager, "surface", "grass", "moss");
    manager.settle_shown(STATUS, "Renamed 'grass' to 'moss' in 1 document.");
    assert_quotes(
        &manager,
        GROUND_PATH,
        &[("grass", 0), ("moss", 2), ("wood", 2), ("surface", 2)],
    );
    manager.settle_shown(LIST, "switch surface (instance): moss, wood, 2 uses");
    assert_eq!(manager.shown(VALUE), "moss");

    // A parameter's name changes without its labels.
    rename(&mut manager, "surface", "", "ground_type");
    manager.settle_shown(STATUS, "Renamed 'surface' to 'ground_type' in 1 document.");
    assert_quotes(
        &manager,
        GROUND_PATH,
        &[("surface", 0), ("ground_type", 2), ("moss", 2)],
    );

    // A state follows into the default and the transitions.
    let group = file(&manager, STATE_GROUP_PATH);
    let calm = group.matches("\"calm\"").count();
    rename(&mut manager, "combat", "calm", "peace");
    manager.settle_shown(STATUS, "Renamed 'calm' to 'peace' in 1 document.");
    assert_quotes(
        &manager,
        STATE_GROUP_PATH,
        &[("calm", 0), ("peace", calm), ("combat", 1)],
    );
    assert!(file(&manager, STATE_GROUP_PATH).contains("default_state = \"peace\""));
    manager.settle_shown(LIST, "state combat: peace, alert, 1 use");

    // A group's own name changes alone.
    rename(&mut manager, "combat", "", "conflict");
    manager.settle_shown(STATUS, "Renamed 'combat' to 'conflict' in 1 document.");
    assert_quotes(
        &manager,
        STATE_GROUP_PATH,
        &[("combat", 0), ("conflict", 1), ("peace", calm)],
    );
    manager.settle_shown(LIST, "state conflict: peace, alert, 1 use");

    // A trigger follows into its stinger table.
    rename(&mut manager, "hit", "", "impact");
    manager.settle_shown(STATUS, "Renamed 'hit' to 'impact' in 1 document.");
    assert_quotes(&manager, RUNNER_PATH, &[("hit", 0), ("impact", 1), ("pace", 2)]);
    manager.settle_shown(LIST, "trigger impact, 1 use");

    manager.stop();
}

#[test]
fn scope_is_chosen_across_documents_and_undoes_as_one_step() {
    let _turn = managed_session_turn();
    let (runner, walker, rival) = (runner(), walker(), rival());
    let mut manager = open(vec![
        (RUNNER_PATH, runner.clone()),
        (WALKER_PATH, walker.clone()),
        (RIVAL_PATH, rival.clone()),
    ]);
    manager.settle_shown(LIST, "rtpc speed (global), 4 uses");

    let set = |manager: &mut EventDocument, name: &str, scope: &str| {
        manager.type_into(NAME, name);
        manager.type_into(SCOPE, scope);
        manager.click(SET_SCOPE);
    };

    // Sharing what two documents declare differently is what the engine refuses.
    let opened = [
        (RUNNER_PATH, runner.as_str()),
        (WALKER_PATH, walker.as_str()),
        (RIVAL_PATH, rival.as_str()),
    ];
    set(&mut manager, "load", "global");
    settle_files(&mut manager, "declare 'load' differently", &opened);
    set(&mut manager, "Distance", "owner");
    settle_files(&mut manager, "is a built-in parameter", &opened);
    set(&mut manager, "speed", "everywhere");
    settle_files(&mut manager, "is not a scope", &opened);

    set(&mut manager, "speed", "owner");
    settle_files(
        &mut manager,
        "'speed' is owner: changed 2 documents.",
        &[(RIVAL_PATH, rival.as_str())],
    );
    assert_quotes(&manager, RUNNER_PATH, &[("OWNER", 1), ("GLOBAL", 0)]);
    // Another shared parameter in the document keeps its own scope.
    assert_quotes(&manager, WALKER_PATH, &[("OWNER", 1), ("GLOBAL", 1)]);
    manager.settle_shown(LIST, "rtpc speed (owner), 4 uses");

    manager.click(UNDO_STEP);
    manager.settle_shown(LIST, "rtpc speed (global), 4 uses");
    settle_files(&mut manager, "Undone.", &opened);

    manager.stop();
}

#[test]
fn a_document_that_refuses_changes_nothing_and_makes_no_step() {
    let _turn = managed_session_turn();
    const ACCEPTS: &str = "assets/audio/aa_accepts.acaciadata";
    const REFUSES: &str = "assets/audio/zz_refuses.acaciadata";
    let declared = |name: &str, rest: &str| {
        format!("name = \"{name}\"\n{HEADER}{STEP}\n[[parameters]]\nname = \"shared\"\n{STOPPED}{rest}")
    };
    // A registered document can become invalid through an external edit.
    let accepts = declared("accepts", "");
    let refuses = declared(
        "refuses",
        "\n[[automation]]\nparameter = \"shared\"\ntarget = { effect_param = { slot = 8, index = 0 } }\npoints = [[0.0, 0.0], [1.0, 1.0]]\n",
    );
    let documents = [(ACCEPTS, accepts.clone()), (REFUSES, declared("refuses", ""))];
    let invalid = refuses.clone();
    let mut manager = EventDocument {
        editor: Documents::package_window(WINDOW, move |session| {
            for (path, text) in &documents {
                let (result, _) = session.write_asset_bytes(path, text.as_bytes(), "Add document");
                assert!(result.is_success(), "{path}: {result:?}");
            }
            // Import validation rejects slot 8, so damage the registered source
            // afterwards to exercise the rename's atomic validation failure.
            let source = std::path::Path::new(session.project_path()).join(REFUSES);
            std::fs::write(source, &invalid).unwrap();
        }),
    };
    manager.settle_shown(LIST, "rtpc shared (instance), 3 uses");
    let untouched = [(ACCEPTS, accepts.as_str()), (REFUSES, refuses.as_str())];

    // A name nothing holds is refused by name.
    rename(&mut manager, "hit", "", "impact");
    manager.settle_shown(STATUS, "No game sync is named 'hit'");

    // A step the refusal below has to leave in place.
    let group = file(&manager, STATE_GROUP_PATH);
    rename(&mut manager, "combat", "", "conflict");
    manager.settle_shown(STATUS, "Renamed 'combat' to 'conflict' in 1 document.");
    manager.settle_shown(LIST, "state conflict");
    let renamed_group = file(&manager, STATE_GROUP_PATH);

    // Nothing is written, not even to the document that would have taken it.
    rename(&mut manager, "shared", "", "pace");
    settle_files(
        &mut manager,
        "Nothing changed: assets/audio/zz_refuses.acaciadata",
        &untouched,
    );
    manager.settle_shown(STATUS, "slot 8");
    manager.settle_shown(LIST, "rtpc shared (instance), 3 uses");
    assert_eq!(manager.shown(NEW_NAME), "pace");

    // No step was made, so undo and redo still walk the one before it.
    manager.click(UNDO_STEP);
    settle_files(&mut manager, "Undone.", &[(STATE_GROUP_PATH, group.as_str())]);
    manager.settle_shown(LIST, "state combat");
    manager.click(REDO_STEP);
    settle_files(&mut manager, "Redone.", &[(STATE_GROUP_PATH, renamed_group.as_str())]);
    for (path, text) in untouched {
        assert_eq!(file(&manager, path), text, "{path}");
    }

    manager.stop();
}

const MIXER_PATH: &str = "settings/project/audio_mixer.acaciadata";
const MIXER: &str = "type = \"acacia.audio.audiomixersettings\"\nfuture_key = \"kept\"\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[bus_bindings]\n\n[[bus_bindings.parameters]]\nname = \"speed\"\nflags = \"GLOBAL\"\nkind = { type = \"continuous\", min = 0.0, max = 1.0, default = 0.0 }\n\n[[bus_bindings.bindings]]\nparameter = \"speed\"\ntarget = { bus_volume = { bus = \"Music\" } }\npoints = [[0.0, 0.0], [1.0, 1.0]]\n\n[[bus_bindings.meters]]\nbus = \"Music\"\nparameter = \"speed\"\n";

/// A rename the mixer's bus bindings follow, on one undo step with the events, since the
/// engine would otherwise run the buses from a parameter nothing else sets.
#[test]
fn a_rename_reaches_the_mixers_bus_bindings_and_undoes_with_the_events() {
    let _turn = managed_session_turn();
    let runner = runner();
    let event = runner.clone();
    let mut manager = EventDocument {
        editor: Documents::package_window(WINDOW, move |session| {
            let (result, _) = session.write_asset_bytes(RUNNER_PATH, event.as_bytes(), "Add runner");
            assert!(result.is_success(), "{result:?}");
            let mixer = std::path::Path::new(session.project_path()).join(MIXER_PATH);
            std::fs::write(mixer, MIXER).unwrap();
        }),
    };
    manager.settle_shown(LIST, "rtpc speed (global)");
    manager.type_into(NAME, "speed");
    manager.settle_shown(USES, "bus_bindings.bindings[0].parameter");
    manager.settle_shown(USES, "bus_bindings.meters[0].parameter");

    // Scope stays with the bindings.
    manager.type_into(SCOPE, "instance");
    manager.click(SET_SCOPE);
    manager.settle_shown(STATUS, "stays global");
    assert_eq!(file(&manager, MIXER_PATH), MIXER);

    rename(&mut manager, "speed", "", "pace");
    manager.settle_shown(STATUS, "Renamed 'speed' to 'pace' in 2 documents.");
    let written = file(&manager, MIXER_PATH);
    assert!(written.contains("future_key = \"kept\""), "{written}");
    let mixer = acacia_audio_session_editor::catalog::load_mixer(&written).unwrap();
    assert_eq!(mixer.bus_bindings.parameters[0].name, "pace");
    assert_eq!(mixer.bus_bindings.bindings[0].parameter, "pace");
    assert_eq!(mixer.bus_bindings.meters[0].parameter, "pace");
    assert_quotes(&manager, RUNNER_PATH, &[("speed", 0)]);

    let on_disk = |editor: &Documents, path: &str| std::fs::read_to_string(editor.project.path().join(path)).unwrap();
    manager.click(UNDO_STEP);
    manager.editor.settle("the rename is undone everywhere", |editor| {
        on_disk(editor, MIXER_PATH) == MIXER && on_disk(editor, RUNNER_PATH) == runner
    });
    manager.click(REDO_STEP);
    manager.editor.settle("the rename is back everywhere", |editor| {
        on_disk(editor, MIXER_PATH) == written
    });

    manager.stop();
}

/// A list longer than the window scrolls in the room below the controls, and
/// its last row comes into the window, where the pointer reaches it.
#[test]
fn a_long_list_scrolls_and_its_last_row_can_be_reached() {
    let _turn = managed_session_turn();
    let parameters: String = (0..80)
        .map(|index| format!("\n[[parameters]]\nname = \"row{index:02}\"\n{STOPPED}"))
        .collect();
    let mut manager = open(vec![(
        RUNNER_PATH,
        format!("name = \"rows\"\n{HEADER}{STEP}{parameters}"),
    )]);
    manager.settle_shown(LIST, "rtpc row79 (instance), 1 use");

    let editor = &mut manager.editor;
    let canvas = editor.canvas(LIST).unwrap();
    let handle = |editor: &Documents, id: &str| {
        let store = editor.app.world.resource::<UIDocumentStore>();
        store
            .get(canvas)
            .unwrap()
            .element_handle(&editor.app.world, id)
            .unwrap()
    };
    let rect = |editor: &Documents, element: Entity| {
        let store = editor.app.world.resource::<UIDocumentStore>();
        presentation_element_rect(&editor.app.world, store.get(canvas).unwrap(), element).unwrap()
    };
    let (lists, list) = (handle(editor, LISTS), handle(editor, LIST));
    let bottom = |editor: &Documents, element| {
        let shown = rect(editor, element);
        shown.y + shown.height.get()
    };
    // The lists keep to the room the window leaves them, so the list runs past their end.
    assert!(
        bottom(editor, list) > bottom(editor, lists),
        "the lists grow to the list's length instead of scrolling it"
    );

    let moved = UIDocumentStore::with_instance_mut(&mut editor.app.world, canvas, |world, document| {
        try_presentation_scroll_into_view(
            world,
            document,
            None,
            canvas,
            list,
            UIScrollAlignment::End,
            UIScrollAlignment::Nearest,
        )
        .unwrap()
    })
    .unwrap();
    run_until_idle(&mut editor.app);
    assert!(moved, "the lists scroll to the list's end");

    // A pointer just above the list's bottom edge lands on its last row.
    let shown = rect(editor, list);
    let last_row = [shown.x + shown.width.get() / 2.0, shown.y + shown.height.get() - 4.0];
    let hit = {
        let store = editor.app.world.resource::<UIDocumentStore>();
        let window = store.get(canvas).unwrap().target_window;
        presentation_hit_test_window(&editor.app.world, &store, window, last_row).unwrap()
    };
    assert_eq!(
        hit.element,
        acacia_events::entity_to_u64(list),
        "the last row at {last_row:?}"
    );

    manager.stop();
}
