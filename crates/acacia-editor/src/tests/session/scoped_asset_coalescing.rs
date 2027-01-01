use super::*;
use crate::project::{replay_counts, reset_replay_counts};
use acacia_asset::ProjectImportStore;
use std::path::{Path, PathBuf};

fn project_session() -> (tempfile::TempDir, PathBuf, EditorSession) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    (temp, project_dir, session)
}

fn seed_imported_file(session: &mut EditorSession, project_dir: &Path, path: &str, bytes: &[u8]) -> (PathBuf, String) {
    let (result, asset_id) = session.write_asset_bytes(path, bytes, "Seed asset");
    assert!(result.is_success(), "seed {path} failed: {result:?}");
    (project_dir.join(path), asset_id.unwrap().to_string())
}

fn current_generation(project_dir: &Path) -> acacia_asset::Sha256Digest {
    ProjectImportStore::open(project_dir)
        .unwrap()
        .generation_sha256()
        .cloned()
        .unwrap()
}

fn write_ok(session: &mut EditorSession, path: &str, bytes: &[u8], label: &str) {
    let (result, _) = session.write_asset_bytes(path, bytes, label);
    assert!(result.is_success(), "write {path} ({label}) failed: {result:?}");
}

#[test]
fn scoped_rewrites_coalesce_within_runs_and_preserve_barrier_order() {
    let (_temp, project_dir, mut session) = project_session();
    let (file_a, asset_a) = seed_imported_file(&mut session, &project_dir, "assets/stroke/a.txt", b"a0");
    let (file_b, asset_b) = seed_imported_file(&mut session, &project_dir, "assets/stroke/b.txt", b"b0");
    assert!(session.clear_undo_history().is_success());
    let gen_before = current_generation(&project_dir);

    let scope = session.begin_operation_scope("Stroke with barriers");
    // Run 1: two rewrites before create barrier.
    write_ok(&mut session, "assets/stroke/a.txt", b"a1", "a1");
    write_ok(&mut session, "assets/stroke/a.txt", b"a2", "a2");
    // Barrier 1: create a new asset file.
    write_ok(&mut session, "assets/stroke/created.txt", b"c0", "create c");
    // Run 2: two rewrites before rename/move barrier.
    write_ok(&mut session, "assets/stroke/a.txt", b"a3", "a3");
    write_ok(&mut session, "assets/stroke/a.txt", b"a4", "a4");
    // Barrier 2: rename/move a.txt -> a_moved.txt.
    let renamed = session.rename_asset(&asset_a, "a_moved.txt");
    assert!(renamed.is_success(), "{renamed:?}");
    // Run 3: two rewrites before delete barrier.
    write_ok(&mut session, "assets/stroke/a_moved.txt", b"a5", "a5");
    write_ok(&mut session, "assets/stroke/a_moved.txt", b"a6", "a6");
    // Barrier 3: delete b.txt.
    let deleted = session.delete_asset(&asset_b);
    assert!(deleted.is_success(), "{deleted:?}");
    // Run 4: two rewrites after delete barrier.
    write_ok(&mut session, "assets/stroke/a_moved.txt", b"a7", "a7");
    write_ok(&mut session, "assets/stroke/a_moved.txt", b"a8", "a8");
    assert!(session.end_operation_scope(scope).is_success());

    let gen_after = current_generation(&project_dir);
    let file_a_moved = project_dir.join("assets/stroke/a_moved.txt");
    let file_created = project_dir.join("assets/stroke/created.txt");

    // 4 coalesced rewrite runs + 3 barriers = 7 operations (not 11).
    assert_eq!(session.asset_undo_op_count(), 7);
    assert_eq!(session.editor_state().next_undo_transaction_ids().len(), 7);
    assert_eq!(session.asset_undo_retained_byte_copies(), 8);

    reset_replay_counts();
    let undone = session.undo();
    assert!(undone.is_success(), "{undone:?}");
    assert_eq!(replay_counts(), (4, 7));
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
    assert!(!file_a_moved.exists());
    assert!(!file_created.exists());
    assert_eq!(std::fs::read(&file_b).unwrap(), b"b0");
    assert_eq!(current_generation(&project_dir), gen_before);
    assert!(!session.can_undo());

    reset_replay_counts();
    let redone = session.redo();
    assert!(redone.is_success(), "{redone:?}");
    assert_eq!(replay_counts(), (4, 7));
    assert!(!file_a.exists());
    assert_eq!(std::fs::read(&file_a_moved).unwrap(), b"a8");
    assert_eq!(std::fs::read(&file_created).unwrap(), b"c0");
    assert!(!file_b.exists());
    assert_eq!(current_generation(&project_dir), gen_after);
}

#[test]
fn scoped_rewrites_interleaved_with_world_and_selection_edits_preserve_exact_order() {
    let (_temp, project_dir, mut session) = project_session();
    let (file_a, _) = seed_imported_file(&mut session, &project_dir, "assets/stroke/a.txt", b"a0");
    let (created_n1, node1) = session.create_node_with_preset("Original", &[], NodeDimension::D3);
    assert!(created_n1.is_success(), "{created_n1:?}");
    let node1 = node1.unwrap();
    assert!(session.select_node(&node1).is_success());
    assert!(session.clear_undo_history().is_success());
    let gen_before = current_generation(&project_dir);

    let scope = session.begin_operation_scope("Interleaved edit");
    write_ok(&mut session, "assets/stroke/a.txt", b"a1", "a1");
    assert!(session.rename_node(&node1, "Mid").is_success());
    let (created_n2, node2) = session.create_node_with_preset("Spawned", &[], NodeDimension::D3);
    assert!(created_n2.is_success(), "{created_n2:?}");
    let node2 = node2.unwrap();
    assert!(session.select_node(&node2).is_success());
    write_ok(&mut session, "assets/stroke/a.txt", b"a2", "a2");
    assert!(session.rename_node(&node1, "Final").is_success());
    write_ok(&mut session, "assets/stroke/a.txt", b"a3", "a3");
    assert!(session.end_operation_scope(scope).is_success());

    let gen_after = current_generation(&project_dir);
    assert_eq!(session.asset_undo_op_count(), 1);
    assert_eq!(session.asset_undo_retained_byte_copies(), 2);

    reset_replay_counts();
    let undone = session.undo();
    assert!(undone.is_success(), "{undone:?}");
    assert_eq!(replay_counts(), (1, 1));
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
    assert_eq!(current_generation(&project_dir), gen_before);
    let snap = session.snapshot();
    assert_eq!(snap.selected_node_id, node1);
    assert_eq!(snap.nodes.iter().find(|n| n.id == node1).unwrap().name, "Original");
    assert!(!snap.nodes.iter().any(|n| n.id == node2));

    reset_replay_counts();
    let redone = session.redo();
    assert!(redone.is_success(), "{redone:?}");
    assert_eq!(replay_counts(), (1, 1));
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a3");
    assert_eq!(current_generation(&project_dir), gen_after);
    let snap = session.snapshot();
    assert_eq!(snap.selected_node_id, node2);
    assert_eq!(snap.nodes.iter().find(|n| n.id == node1).unwrap().name, "Final");
    assert!(snap.nodes.iter().any(|n| n.id == node2));
}

#[test]
fn scoped_noop_rewrites_drop_unchanged_files_and_empty_scope_records_no_step() {
    let (_temp, project_dir, mut session) = project_session();
    let (file_a, _) = seed_imported_file(&mut session, &project_dir, "assets/stroke/a.txt", b"a0");
    let (file_b, _) = seed_imported_file(&mut session, &project_dir, "assets/stroke/b.txt", b"b0");
    assert!(session.clear_undo_history().is_success());

    // Part A: every file returns to its first "before" bytes -> no undo step recorded.
    let scope = session.begin_operation_scope("Roundtrip");
    write_ok(&mut session, "assets/stroke/a.txt", b"a1", "a1");
    write_ok(&mut session, "assets/stroke/a.txt", b"a2", "a2");
    write_ok(&mut session, "assets/stroke/a.txt", b"a0", "a0");
    assert!(session.end_operation_scope(scope).is_success());
    assert!(!session.can_undo(), "empty coalesced scope must record no undo step");
    assert_eq!(session.next_undo_label(), None);
    assert_eq!(session.asset_undo_op_count(), 0);
    assert_eq!(session.asset_undo_retained_byte_copies(), 0);

    // Prior undo step remains playable after a dropped no-op scope.
    write_ok(&mut session, "assets/stroke/a.txt", b"before-noop", "Prior edit");
    let scope = session.begin_operation_scope("Noop over prior");
    write_ok(&mut session, "assets/stroke/a.txt", b"temp", "temp");
    write_ok(&mut session, "assets/stroke/a.txt", b"before-noop", "restore");
    assert!(session.end_operation_scope(scope).is_success());
    assert_eq!(session.next_undo_label(), Some("Prior edit"));
    assert!(session.undo().is_success());
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
    assert!(session.clear_undo_history().is_success());

    // Part B: one file cancels out and drops out while another file stays.
    let scope = session.begin_operation_scope("Partial noop");
    write_ok(&mut session, "assets/stroke/a.txt", b"a1", "a1");
    write_ok(&mut session, "assets/stroke/b.txt", b"b1", "b1");
    write_ok(&mut session, "assets/stroke/a.txt", b"a0", "a0");
    write_ok(&mut session, "assets/stroke/b.txt", b"b2", "b2");
    assert!(session.end_operation_scope(scope).is_success());
    assert_eq!(session.asset_undo_op_count(), 1);
    assert_eq!(session.asset_undo_retained_byte_copies(), 2);

    reset_replay_counts();
    assert!(session.undo().is_success());
    assert_eq!(replay_counts(), (1, 1), "dropped file must not be written on undo");
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
    assert_eq!(std::fs::read(&file_b).unwrap(), b"b0");

    reset_replay_counts();
    assert!(session.redo().is_success());
    assert_eq!(replay_counts(), (1, 1), "dropped file must not be written on redo");
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
    assert_eq!(std::fs::read(&file_b).unwrap(), b"b2");

    // Part C: all asset files drop out while a non-asset command remains.
    assert!(session.clear_undo_history().is_success());
    let root_id = session.snapshot().nodes[0].id.clone();
    let root_before = session.snapshot().nodes[0].name.clone();
    let scope = session.begin_operation_scope("Node survives noop asset");
    write_ok(&mut session, "assets/stroke/a.txt", b"a1", "a1");
    assert!(session.rename_node(&root_id, "Kept").is_success());
    write_ok(&mut session, "assets/stroke/a.txt", b"a0", "a0");
    assert!(session.end_operation_scope(scope).is_success());
    assert_eq!(session.next_undo_label(), Some("Node survives noop asset"));
    assert_eq!(session.asset_undo_op_count(), 0);

    reset_replay_counts();
    assert!(session.undo().is_success());
    assert_eq!(replay_counts(), (0, 0));
    assert_eq!(session.snapshot().nodes[0].name, root_before);
}

#[test]
fn hundred_writes_in_one_scope_coalesce_to_one_step_two_copies_and_one_write() {
    let (_temp, project_dir, mut session) = project_session();
    let initial = b"initial-tile-0000";
    let (tile_file, _) = seed_imported_file(&mut session, &project_dir, "assets/terrain/tile.txt", initial);
    assert!(session.clear_undo_history().is_success());
    let gen_before = current_generation(&project_dir);

    let scope = session.begin_operation_scope("Terrain brush stroke");
    let mut latest = Vec::new();
    for step in 1..=100u32 {
        latest = format!("tile-stroke-{step:04}").into_bytes();
        write_ok(&mut session, "assets/terrain/tile.txt", &latest, "Brush dab");
    }
    // Memory stays bounded to 1 coalesced operation and 2 byte copies during the open scope.
    assert_eq!(session.asset_undo_op_count(), 1);
    assert_eq!(session.asset_undo_retained_byte_copies(), 2);
    assert!(session.end_operation_scope(scope).is_success());

    let gen_after = current_generation(&project_dir);
    assert_eq!(session.next_undo_label(), Some("Terrain brush stroke"));
    assert_eq!(session.editor_state().next_undo_transaction_ids().len(), 1);
    assert_eq!(session.asset_undo_op_count(), 1);
    assert_eq!(session.asset_undo_retained_byte_copies(), 2);
    assert_eq!(session.asset_undo_retained_bytes(), initial.len() + latest.len());

    reset_replay_counts();
    let undone = session.undo();
    assert!(undone.is_success(), "{undone:?}");
    assert_eq!(
        replay_counts(),
        (1, 1),
        "undo must perform 1 file write and 1 generation switch"
    );
    assert_eq!(std::fs::read(&tile_file).unwrap(), initial);
    assert_eq!(current_generation(&project_dir), gen_before);
    assert!(!session.can_undo());
    assert!(session.can_redo());

    reset_replay_counts();
    let redone = session.redo();
    assert!(redone.is_success(), "{redone:?}");
    assert_eq!(
        replay_counts(),
        (1, 1),
        "redo must perform 1 file write and 1 generation switch"
    );
    assert_eq!(std::fs::read(&tile_file).unwrap(), latest);
    assert_eq!(current_generation(&project_dir), gen_after);
    assert!(session.can_undo());
    assert!(!session.can_redo());
}

#[test]
fn abort_operation_scope_restores_touched_files_and_generation_across_barriers() {
    let (_temp, project_dir, mut session) = project_session();
    let (file_a, asset_a) = seed_imported_file(&mut session, &project_dir, "assets/stroke/a.txt", b"a0");
    let (file_b, _) = seed_imported_file(&mut session, &project_dir, "assets/stroke/b.txt", b"b0");
    assert!(session.clear_undo_history().is_success());
    let gen_before = current_generation(&project_dir);

    // Part A: pure rewrites aborted -> 1 write per touched file, 1 generation switch, no leftover redo.
    let scope = session.begin_abortable_operation_scope("Abort stroke");
    write_ok(&mut session, "assets/stroke/a.txt", b"a1", "a1");
    write_ok(&mut session, "assets/stroke/a.txt", b"a2", "a2");
    write_ok(&mut session, "assets/stroke/a.txt", b"a3", "a3");
    write_ok(&mut session, "assets/stroke/b.txt", b"b1", "b1");
    write_ok(&mut session, "assets/stroke/b.txt", b"b2", "b2");
    reset_replay_counts();
    let aborted = session.abort_operation_scope(scope);
    assert!(aborted.is_success(), "{aborted:?}");
    assert_eq!(replay_counts(), (2, 1));
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
    assert_eq!(std::fs::read(&file_b).unwrap(), b"b0");
    assert_eq!(current_generation(&project_dir), gen_before);
    assert!(!session.can_undo());
    assert!(!session.can_redo());
    assert_eq!(session.asset_undo_op_count(), 0);
    assert_eq!(session.asset_redo_op_count(), 0);

    // Part B: barriers inside aborted scope restore files and generation in exact reverse order.
    let scope = session.begin_abortable_operation_scope("Abort barriers");
    write_ok(&mut session, "assets/stroke/a.txt", b"a1", "a1");
    write_ok(&mut session, "assets/stroke/a.txt", b"a2", "a2");
    write_ok(&mut session, "assets/stroke/c.txt", b"c0", "create c");
    assert!(session.rename_asset(&asset_a, "a_moved.txt").is_success());
    write_ok(&mut session, "assets/stroke/a_moved.txt", b"a3", "a3");
    write_ok(&mut session, "assets/stroke/a_moved.txt", b"a4", "a4");
    reset_replay_counts();
    let aborted = session.abort_operation_scope(scope);
    assert!(aborted.is_success(), "{aborted:?}");
    assert_eq!(replay_counts(), (2, 4));
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
    assert!(!project_dir.join("assets/stroke/a_moved.txt").exists());
    assert!(!project_dir.join("assets/stroke/c.txt").exists());
    assert_eq!(current_generation(&project_dir), gen_before);
    assert_eq!(session.asset_undo_op_count(), 0);
    assert_eq!(session.asset_redo_op_count(), 0);

    // Part C: aborting an inner abortable scope restores only the inner scope while outer commits.
    let outer = session.begin_operation_scope("Outer");
    write_ok(&mut session, "assets/stroke/a.txt", b"a1", "a1");
    write_ok(&mut session, "assets/stroke/a.txt", b"a2", "a2");
    let inner = session.begin_abortable_operation_scope("Inner");
    write_ok(&mut session, "assets/stroke/a.txt", b"a3", "a3");
    write_ok(&mut session, "assets/stroke/a.txt", b"a4", "a4");
    reset_replay_counts();
    let inner_aborted = session.abort_operation_scope(inner);
    assert!(inner_aborted.is_success(), "{inner_aborted:?}");
    assert_eq!(replay_counts(), (1, 1));
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a2");
    write_ok(&mut session, "assets/stroke/a.txt", b"a5", "a5");
    assert!(session.end_operation_scope(outer).is_success());
    assert_eq!(session.asset_undo_op_count(), 1);
    assert_eq!(session.asset_undo_retained_byte_copies(), 2);

    reset_replay_counts();
    assert!(session.undo().is_success());
    assert_eq!(replay_counts(), (1, 1));
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
    assert_eq!(current_generation(&project_dir), gen_before);
}

#[test]
fn nested_scopes_coalesce_into_outermost_and_out_of_scope_writes_stay_separate() {
    let (_temp, project_dir, mut session) = project_session();
    let (file_a, _) = seed_imported_file(&mut session, &project_dir, "assets/stroke/a.txt", b"a0");
    assert!(session.clear_undo_history().is_success());
    let gen_before = current_generation(&project_dir);

    // Part A: 3-level nesting coalesces into outermost scope.
    let outer = session.begin_operation_scope("Outer");
    write_ok(&mut session, "assets/stroke/a.txt", b"a1", "a1");
    let inner1 = session.begin_operation_scope("Inner 1");
    write_ok(&mut session, "assets/stroke/a.txt", b"a2", "a2");
    let inner2 = session.begin_operation_scope("Inner 2");
    write_ok(&mut session, "assets/stroke/a.txt", b"a3", "a3");
    write_ok(&mut session, "assets/stroke/a.txt", b"a4", "a4");
    assert!(session.end_operation_scope(inner2).is_success());
    write_ok(&mut session, "assets/stroke/a.txt", b"a5", "a5");
    assert!(session.end_operation_scope(inner1).is_success());
    write_ok(&mut session, "assets/stroke/a.txt", b"a6", "a6");
    assert!(session.end_operation_scope(outer).is_success());

    assert_eq!(session.asset_undo_op_count(), 1);
    assert_eq!(session.asset_undo_retained_byte_copies(), 2);
    assert_eq!(session.next_undo_label(), Some("Outer"));

    reset_replay_counts();
    assert!(session.undo().is_success());
    assert_eq!(replay_counts(), (1, 1));
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
    assert_eq!(current_generation(&project_dir), gen_before);

    reset_replay_counts();
    assert!(session.redo().is_success());
    assert_eq!(replay_counts(), (1, 1));
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a6");

    // Part B: nested scope cancelling outer rewrite drops the step completely.
    assert!(session.undo().is_success());
    assert!(session.clear_undo_history().is_success());
    let outer = session.begin_operation_scope("Outer cancel");
    write_ok(&mut session, "assets/stroke/a.txt", b"a1", "a1");
    let inner = session.begin_operation_scope("Inner cancel");
    write_ok(&mut session, "assets/stroke/a.txt", b"a0", "a0");
    assert!(session.end_operation_scope(inner).is_success());
    assert!(session.end_operation_scope(outer).is_success());
    assert!(!session.can_undo());
    assert_eq!(session.asset_undo_op_count(), 0);

    // Part C: writes outside any scope remain separate steps.
    write_ok(&mut session, "assets/stroke/a.txt", b"out1", "Out 1");
    write_ok(&mut session, "assets/stroke/a.txt", b"out2", "Out 2");
    write_ok(&mut session, "assets/stroke/a.txt", b"out3", "Out 3");
    assert_eq!(session.asset_undo_op_count(), 3);
    assert_eq!(session.asset_undo_retained_byte_copies(), 6);
    assert!(session.undo().is_success());
    assert_eq!(std::fs::read(&file_a).unwrap(), b"out2");
    assert!(session.undo().is_success());
    assert_eq!(std::fs::read(&file_a).unwrap(), b"out1");
    assert!(session.undo().is_success());
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
}

#[test]
fn mid_scope_failed_write_leaves_coalesced_operation_matching_disk() {
    const INPUT_PATH: &str = "assets/input/controls.acaciadata";
    let make_input = |action: &str| {
        format!(
            concat!(
                "type = \"acacia.input.inputactionmap\"\n\n",
                "[maps.Gameplay]\n",
                "default = true\n\n",
                "[maps.Gameplay.actions.{action}]\n",
                "type = \"Button\"\n",
            ),
            action = action,
        )
        .into_bytes()
    };

    let (_temp, project_dir, mut session) = project_session();
    let v0 = make_input("Jump");
    let v1 = make_input("Dash");
    let v2 = make_input("Slide");
    let v3 = make_input("Glide");
    let (file, _) = seed_imported_file(&mut session, &project_dir, INPUT_PATH, &v0);
    assert!(session.clear_undo_history().is_success());
    let gen_before = current_generation(&project_dir);

    // Part A: failure at end of scope does not advance coalesced after-state.
    let scope = session.begin_operation_scope("Failed at tail");
    write_ok(&mut session, INPUT_PATH, &v1, "v1");
    write_ok(&mut session, INPUT_PATH, &v2, "v2");
    let (failed_import, _) = session.write_asset_bytes(INPUT_PATH, b"not valid toml = = =", "Broken");
    assert!(!failed_import.is_success(), "invalid asset bytes must fail import");
    assert_eq!(std::fs::read(&file).unwrap(), v2);
    let (failed_path, _) = session.write_asset_bytes("../escape.txt", b"bad", "Bad path");
    assert!(!failed_path.is_success(), "invalid path must fail");
    assert!(session.end_operation_scope(scope).is_success());

    assert_eq!(session.asset_undo_op_count(), 1);
    assert_eq!(session.asset_undo_retained_byte_copies(), 2);
    reset_replay_counts();
    assert!(session.undo().is_success());
    assert_eq!(replay_counts(), (1, 1));
    assert_eq!(std::fs::read(&file).unwrap(), v0);
    assert_eq!(current_generation(&project_dir), gen_before);
    reset_replay_counts();
    assert!(session.redo().is_success());
    assert_eq!(replay_counts(), (1, 1));
    assert_eq!(std::fs::read(&file).unwrap(), v2);

    // Part B: failure in the middle followed by another valid write still coalesces cleanly.
    assert!(session.undo().is_success());
    assert!(session.clear_undo_history().is_success());
    let scope = session.begin_operation_scope("Failed mid scope");
    write_ok(&mut session, INPUT_PATH, &v1, "v1");
    let (failed_mid, _) = session.write_asset_bytes(INPUT_PATH, b"not valid toml = = =", "Broken mid");
    assert!(!failed_mid.is_success());
    assert_eq!(std::fs::read(&file).unwrap(), v1);
    write_ok(&mut session, INPUT_PATH, &v3, "v3");
    assert!(session.end_operation_scope(scope).is_success());

    let gen_after = current_generation(&project_dir);
    assert_eq!(session.asset_undo_op_count(), 1);
    assert_eq!(session.asset_undo_retained_byte_copies(), 2);
    reset_replay_counts();
    assert!(session.undo().is_success());
    assert_eq!(replay_counts(), (1, 1));
    assert_eq!(std::fs::read(&file).unwrap(), v0);
    assert_eq!(current_generation(&project_dir), gen_before);
    reset_replay_counts();
    assert!(session.redo().is_success());
    assert_eq!(replay_counts(), (1, 1));
    assert_eq!(std::fs::read(&file).unwrap(), v3);
    assert_eq!(current_generation(&project_dir), gen_after);
}

#[test]
fn leaked_inner_scope_abort_and_close_operation_scopes_coalesce_rewrites() {
    let (_temp, project_dir, mut session) = project_session();
    let (file_a, _) = seed_imported_file(&mut session, &project_dir, "assets/stroke/a.txt", b"a0");
    assert!(session.clear_undo_history().is_success());
    let gen_before = current_generation(&project_dir);

    // Leaked inner scope aborted by outer scope folds before undo so abort does 1 write.
    let outer = session.begin_abortable_operation_scope("Outer leaked");
    write_ok(&mut session, "assets/stroke/a.txt", b"a1", "a1");
    let _leaked = session.begin_operation_scope("Leaked inner");
    write_ok(&mut session, "assets/stroke/a.txt", b"a2", "a2");
    write_ok(&mut session, "assets/stroke/a.txt", b"a3", "a3");
    reset_replay_counts();
    let aborted = session.abort_operation_scope(outer);
    assert!(aborted.is_success(), "{aborted:?}");
    assert_eq!(replay_counts(), (1, 1));
    assert_eq!(session.operation_scope_depth(), 0);
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
    assert_eq!(current_generation(&project_dir), gen_before);
    assert_eq!(session.asset_undo_op_count(), 0);
    assert_eq!(session.asset_redo_op_count(), 0);

    // close_operation_scopes folds nested scopes into the outermost scope.
    let _outer = session.begin_operation_scope("Closed outer");
    write_ok(&mut session, "assets/stroke/a.txt", b"b1", "b1");
    let _inner = session.begin_operation_scope("Closed inner");
    write_ok(&mut session, "assets/stroke/a.txt", b"b2", "b2");
    assert!(session.close_operation_scopes(0, "test teardown"));
    assert_eq!(session.operation_scope_depth(), 0);
    assert_eq!(session.next_undo_label(), Some("Closed outer"));
    assert_eq!(session.asset_undo_op_count(), 1);
    assert_eq!(session.asset_undo_retained_byte_copies(), 2);

    reset_replay_counts();
    assert!(session.undo().is_success());
    assert_eq!(replay_counts(), (1, 1));
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
    assert_eq!(current_generation(&project_dir), gen_before);
}

#[test]
fn metadata_barrier_and_multi_file_rewrites_coalesce_cleanly() {
    let (_temp, project_dir, mut session) = project_session();
    let (file_a, asset_a) = seed_imported_file(&mut session, &project_dir, "assets/stroke/a.txt", b"a0");
    let (file_b, _) = seed_imported_file(&mut session, &project_dir, "assets/stroke/b.txt", b"b0");
    assert!(session.clear_undo_history().is_success());
    let gen_before = current_generation(&project_dir);

    let scope = session.begin_operation_scope("Labels barrier and multi-file");
    // Interleaved writes to two files before label barrier; a returns to a0 then changes again.
    write_ok(&mut session, "assets/stroke/a.txt", b"a1", "a1");
    write_ok(&mut session, "assets/stroke/b.txt", b"b1", "b1");
    write_ok(&mut session, "assets/stroke/a.txt", b"a0", "a0");
    write_ok(&mut session, "assets/stroke/b.txt", b"b2", "b2");
    write_ok(&mut session, "assets/stroke/a.txt", b"a2", "a2");
    // Metadata-only barrier (set_asset_labels).
    assert!(session.set_asset_labels(&asset_a, vec!["hero".into()]).is_success());
    // Rewrites after label barrier.
    write_ok(&mut session, "assets/stroke/a.txt", b"a3", "a3");
    write_ok(&mut session, "assets/stroke/a.txt", b"a4", "a4");
    assert!(session.end_operation_scope(scope).is_success());

    // 1 coalesced op (a+b) + 1 label barrier + 1 coalesced op (a) = 3 ops.
    assert_eq!(session.asset_undo_op_count(), 3);
    assert_eq!(session.asset_undo_retained_byte_copies(), 6);

    reset_replay_counts();
    assert!(session.undo().is_success());
    assert_eq!(replay_counts(), (3, 3));
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
    assert_eq!(std::fs::read(&file_b).unwrap(), b"b0");
    assert_eq!(current_generation(&project_dir), gen_before);
    assert!(
        session
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.id == asset_a)
            .unwrap()
            .labels
            .is_empty()
    );

    reset_replay_counts();
    assert!(session.redo().is_success());
    assert_eq!(replay_counts(), (3, 3));
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a4");
    assert_eq!(std::fs::read(&file_b).unwrap(), b"b2");
    assert_eq!(
        session
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.id == asset_a)
            .unwrap()
            .labels,
        vec!["hero".to_string()]
    );
}

#[test]
fn abort_operation_scope_route_restores_files_without_undo_or_redo_and_refuses_invalid_scopes() {
    use crate::host::EditorHost;
    use acacia_editor_protocol::routes::api;
    use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostValue};

    let (_temp, project_dir, mut session) = project_session();
    let (file_a, _) = seed_imported_file(&mut session, &project_dir, "assets/stroke/a.txt", b"a0");
    let (file_b, _) = seed_imported_file(&mut session, &project_dir, "assets/stroke/b.txt", b"b0");
    assert!(session.clear_undo_history().is_success());
    let gen_before = current_generation(&project_dir);

    let host = EditorHost::new();
    let end_req = |id: u64| {
        EditorHostRequest::new(api::EDITOR_SESSION_UNDO_END_OPERATION_SCOPE)
            .with_argument("id", EditorHostValue::U64(id))
    };
    let abort_req = |id: u64| {
        EditorHostRequest::new(api::EDITOR_SESSION_UNDO_ABORT_OPERATION_SCOPE)
            .with_argument("id", EditorHostValue::U64(id))
    };

    // Outside any open scope: exact same error kind and message shape as EndOperationScope.
    let end_outside = host.dispatch(&mut session, end_req(42));
    let abort_outside = host.dispatch(&mut session, abort_req(42));
    let end_err = end_outside.error.expect("end outside scope must fail");
    let abort_err = abort_outside.error.expect("abort outside scope must fail");
    assert_eq!(abort_err.kind, EditorHostErrorKind::State);
    assert_eq!(abort_err.kind, end_err.kind);
    assert_eq!(abort_err.message, end_err.message);

    // Non-innermost scope id is refused with the same NotInnermost error shape as EndOperationScope.
    let outer = session.begin_operation_scope("Outer");
    let inner = session.begin_operation_scope("Inner");
    let end_non_inner = host.dispatch(&mut session, end_req(outer));
    let abort_non_inner = host.dispatch(&mut session, abort_req(outer));
    assert_eq!(
        abort_non_inner.error.as_ref().map(|e| (&e.kind, &e.message)),
        end_non_inner.error.as_ref().map(|e| (&e.kind, &e.message))
    );
    assert!(host.dispatch(&mut session, abort_req(inner)).is_success());
    assert!(host.dispatch(&mut session, abort_req(outer)).is_success());

    // Begin via route, write multiple times across two files, then abort via route:
    // restores every touched file and import generation in 1 write per file, leaving no undo/redo.
    let began = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_UNDO_BEGIN_OPERATION_SCOPE)
            .with_argument("label", "Sculpt terrain".into()),
    );
    let Some(EditorHostValue::U64(scope_id)) = began.value else {
        panic!("expected scope id, got {began:?}");
    };
    write_ok(&mut session, "assets/stroke/a.txt", b"a1", "a1");
    write_ok(&mut session, "assets/stroke/b.txt", b"b1", "b1");
    write_ok(&mut session, "assets/stroke/a.txt", b"a2", "a2");

    reset_replay_counts();
    let aborted = host.dispatch(&mut session, abort_req(scope_id));
    assert!(aborted.is_success(), "{aborted:?}");
    assert_eq!(replay_counts(), (2, 1));
    assert_eq!(std::fs::read(&file_a).unwrap(), b"a0");
    assert_eq!(std::fs::read(&file_b).unwrap(), b"b0");
    assert_eq!(current_generation(&project_dir), gen_before);
    assert!(!session.can_undo());
    assert!(!session.can_redo());
    assert_eq!(session.asset_undo_op_count(), 0);
    assert_eq!(session.asset_redo_op_count(), 0);

    // Aborting the already-aborted scope fails with NotOpen.
    let second_abort = host.dispatch(&mut session, abort_req(scope_id));
    let second_err = second_abort.error.expect("second abort must fail");
    assert_eq!(second_err.kind, EditorHostErrorKind::State);
    assert!(second_err.message.contains("is not open"));
}

/// A journal keeps the files of a step to undo it from, so they count toward
/// the history limit and go with the step.
#[test]
fn the_files_of_a_dropped_step_leave_the_journal() {
    let (_temp, project_dir, mut session) = project_session();
    let (file, _) = seed_imported_file(&mut session, &project_dir, "assets/large.txt", b"seed");
    assert!(session.clear_undo_history().is_success());
    session.set_undo_history_limit(2_000_000);

    for content in *b"1234" {
        write_ok(&mut session, "assets/large.txt", &[content; 500_000], "Write");
    }
    // The first write keeps half a megabyte and each later one a whole, the
    // asset lists beside them more, so two of them pass two megabytes.
    assert_eq!(session.asset_undo_op_count(), 1);
    assert_eq!(session.asset_undo_retained_bytes(), 1_000_000);

    assert!(session.undo().is_success());
    assert_eq!(std::fs::read(&file).unwrap(), [b'3'; 500_000]);
    assert!(!session.can_undo());
    assert!(session.redo().is_success());
    assert_eq!(std::fs::read(&file).unwrap(), [b'4'; 500_000]);
}
