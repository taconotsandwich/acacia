use super::*;

fn assets(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = root.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    root
}

const PANEL: &str = "<html><head><link rel=\"stylesheet\" href=\"panel.css\"></head><body><div class=\"panel\">Panel</div></body></html>";

#[test]
fn documents_compile_with_inlined_stylesheets_under_their_package_path() {
    let root = assets(&[
        ("ui/panel.html", PANEL),
        ("ui/panel.css", ".panel { width: 10px; }"),
        ("ui/nested/empty.html", "<html><body></body></html>"),
        ("ui/notes.txt", "not a document"),
    ]);
    let out = tempfile::tempdir().unwrap();

    let documents = compile_documents("fixture-package", root.path(), out.path()).unwrap();

    assert_eq!(documents, ["ui/nested/empty.html", "ui/panel.html"]);
    for path in &documents {
        let bytes = std::fs::read(out.path().join(path)).unwrap();
        acacia_ui_compiler::CompiledUiDocument::from_bytes(&bytes).unwrap();
    }
    assert!(!out.path().join("ui/notes.txt").exists());
    assert!(!out.path().join("ui/panel.css").exists());
}

#[test]
fn a_linked_stylesheet_is_replaced_by_its_rules() {
    let root = assets(&[("panel.css", ".panel { width: 10px; }")]);
    let inlined = inline_stylesheets(root.path(), "panel.html", PANEL).unwrap();
    assert!(!inlined.contains("<link"), "{inlined}");
    assert!(
        inlined.contains("<style>.panel { width: 10px; }</style>"),
        "{inlined}"
    );
}

#[test]
fn stylesheets_outside_the_assets_and_bad_package_ids_are_refused() {
    let out = tempfile::tempdir().unwrap();
    for href in [
        "../shared.css",
        "project://assets/ui/editor.css",
        "/abs.css",
    ] {
        let root = assets(&[("panel.html", &PANEL.replace("panel.css", href))]);
        let error = compile_documents("fixture-package", root.path(), out.path()).unwrap_err();
        assert!(
            error.contains("inside the package's editor assets"),
            "{href}: {error}"
        );
    }
    let missing = assets(&[("panel.html", PANEL)]);
    assert!(compile_documents("fixture-package", missing.path(), out.path()).is_err());
    let root = assets(&[]);
    for package in ["", "Fixture", "fixture/package"] {
        assert!(
            compile_documents(package, root.path(), out.path()).is_err(),
            "{package}"
        );
    }
}
