use std::path::Path;

use acacia_paths::install::{Bundle, INSTALL_IDENTITY_FILE};

use super::*;

#[cfg(unix)]
mod process;

fn write_file(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"").unwrap();
}

fn installed(bundle: Bundle) -> Bundle {
    write_file(&bundle.resources_dir().join(INSTALL_IDENTITY_FILE));
    bundle
}

fn not_on_path() -> Option<PathBuf> {
    panic!("a bundled editor must not look on PATH")
}

#[test]
fn a_helper_editor_runs_its_outer_bundle_cli() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = installed(Bundle::macos(temp.path().join("acacia.app/Contents")));
    write_file(&bundle.tool(Tool::Cli));
    let layout = InstallLayout::of_executable(&bundle.tool(Tool::Editor));

    assert_eq!(
        resolve_acacia_binary_in(layout.as_ref(), not_on_path).unwrap(),
        bundle.tool(Tool::Cli)
    );
}

#[test]
fn a_prefix_editor_runs_the_cli_in_bin() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = installed(Bundle::prefix(temp.path().join("acacia-ubuntu")));
    write_file(&bundle.tool(Tool::Cli));
    let layout = InstallLayout::of_executable(&bundle.tool(Tool::Editor));

    assert_eq!(
        resolve_acacia_binary_in(layout.as_ref(), not_on_path).unwrap(),
        temp.path().join("acacia-ubuntu/bin").join(Tool::Cli.file_name())
    );
}

#[test]
fn a_bundle_without_its_cli_never_falls_back_to_path() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = installed(Bundle::macos(temp.path().join("acacia.app/Contents")));
    let layout = InstallLayout::Bundle(bundle.clone());

    let error = resolve_acacia_binary_in(Some(&layout), not_on_path).unwrap_err();

    assert!(matches!(error, RouteWorkerError::CliNotFound(_)));
    assert!(
        error
            .to_string()
            .contains(&bundle.tool(Tool::Cli).display().to_string()),
        "{error}"
    );
}

#[test]
fn cargo_output_prefers_the_cli_beside_the_editor() {
    let temp = tempfile::tempdir().unwrap();
    let layout = InstallLayout::Flat(temp.path().join("target/debug"));
    write_file(&layout.tool(Tool::Cli));

    assert_eq!(
        resolve_acacia_binary_in(Some(&layout), not_on_path).unwrap(),
        layout.tool(Tool::Cli)
    );
}

#[test]
fn cargo_output_without_a_cli_looks_on_path() {
    let temp = tempfile::tempdir().unwrap();
    let layout = InstallLayout::Flat(temp.path().join("target/debug"));
    let on_path = temp.path().join("bin/acacia");

    assert_eq!(
        resolve_acacia_binary_in(Some(&layout), || Some(on_path.clone())).unwrap(),
        on_path
    );
    let error = resolve_acacia_binary_in(Some(&layout), || None).unwrap_err();
    assert!(
        matches!(
            &error,
            RouteWorkerError::CliNotFound(detail)
                if detail.contains(&layout.tool(Tool::Cli).display().to_string())
        ),
        "{error}"
    );
}

#[test]
fn a_worker_needs_an_open_project() {
    let error = prepare_route_worker("", "Acacia.Project.Check", Value::Null).unwrap_err();
    assert_eq!(error, RouteWorkerError::NoOpenProject);
    assert_eq!(error.to_string(), "No project is open.");
}
