#[cfg(feature = "editor-package-acacia-editor")]
mod control;
#[cfg(feature = "editor-package-acacia-editor")]
mod dock;
#[cfg(feature = "editor-package-acacia-graph")]
mod graph_projection;
#[cfg(feature = "editor-package-acacia-editor")]
mod managed_editor;
#[cfg(feature = "editor-package-acacia-editor")]
mod new_project;
#[cfg(feature = "editor-package-acacia-editor")]
mod thumbnails;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-rendering3d"
))]
mod viewport;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    not(feature = "editor-package-acacia-rendering3d")
))]
mod viewport_base;
#[cfg(feature = "editor-package-acacia-editor")]
mod viewport_contract;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-rendering3d"
))]
mod viewport_world;

#[cfg(feature = "editor-package-acacia-editor")]
slint::include_modules!();

#[cfg(feature = "editor-package-acacia-editor")]
mod app;

#[cfg(feature = "editor-package-acacia-editor")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(feature = "acceptance-hierarchy-driver")]
    if app::acceptance_hierarchy_driver::requested() {
        return app::acceptance_hierarchy_driver::run_stdio();
    }
    if wants_help() {
        print_help();
        return Ok(());
    }
    app::main()
}

#[cfg(not(feature = "editor-package-acacia-editor"))]
fn main() {
    if wants_help() {
        print_help();
        return;
    }
    eprintln!(
        "acacia-editor-shell was built without the acacia-editor package; enable editor-package-acacia-editor to run the editor shell."
    );
}

fn wants_help() -> bool {
    std::env::args_os().skip(1).any(|arg| is_help(&arg))
}

fn is_help(arg: &std::ffi::OsStr) -> bool {
    matches!(arg.to_str(), Some("--help" | "-h"))
}

const HELP_TEXT: &str = "\
Usage:
  acacia-editor-shell [project-path]

Open the Acacia editor shell. If PROJECT_PATH is omitted, the editor reads
ACACIA_EDITOR_PROJECT, then falls back to its packaged default.

The preferred front door is `acacia-launcher`.
";

fn print_help() {
    print!("{HELP_TEXT}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_text_is_stable() {
        assert_eq!(
            HELP_TEXT,
            "\
Usage:
  acacia-editor-shell [project-path]

Open the Acacia editor shell. If PROJECT_PATH is omitted, the editor reads
ACACIA_EDITOR_PROJECT, then falls back to its packaged default.

The preferred front door is `acacia-launcher`.
"
        );
    }
}
