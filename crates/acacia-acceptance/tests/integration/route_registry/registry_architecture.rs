use std::{
    fs,
    path::{Path, PathBuf},
};

use acacia_editor_protocol::routes::route_ids;

#[test]
fn generated_managed_route_file_matches_bindgen_output() {
    crate::initialize_editor_registry();
    let workspace = workspace_root();
    let generated = workspace.join("dotnet/Acacia/Editor/EditorRoutes.g.cs");
    let source = fs::read_to_string(generated).unwrap();
    assert!(
        source == acacia_bindgen::emit_editor_routes::emit(route_ids()),
        "regenerate EditorRoutes.g.cs with cargo run -p acacia-editor-cli --bin acacia-editor-routes \
         --locked"
    );
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .to_path_buf()
}
