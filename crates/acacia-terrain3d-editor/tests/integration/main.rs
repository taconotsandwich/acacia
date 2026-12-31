//! Host and end-to-end integration tests for `acacia-terrain3d-editor`.

mod authoring;
mod brush_editing;
mod brush_query;
mod csharp_proofs;
mod linkage;

pub(crate) fn init_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(acacia_terrain3d_editor::register);
}

pub(crate) fn open_terrain3d_session(project_dir: &std::path::Path) -> acacia_editor::session::EditorSession {
    init_registry();
    std::fs::create_dir_all(project_dir.join("assets")).expect("create assets dir");
    std::fs::write(
        project_dir.join("terrain3d-editor-test.acaprj"),
        "[project]\n\n\
         [engine]\nversion = \"0.1.0\"\n\n\
         [engine.packages]\nenabled = [\"acacia-terrain3d\"]\n",
    )
    .expect("write project manifest");
    let worker = acacia_editor::project::fixture_worker_executable();
    let (session, _) =
        acacia_editor::session::EditorSession::open_project(project_dir, Some(&worker)).expect("open project");
    session
}
