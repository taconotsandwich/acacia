use acacia_editor_rs::{editor_window, EditorWindow};

#[derive(Default)]
struct Window { path: std::path::PathBuf }
#[editor_window(id = "unsupported", fields = [path])]
impl EditorWindow for Window {}
fn main() {}
