use super::*;

#[test]
fn linked_stylesheet_resolves_relative_to_the_document() {
    let project = tempfile::tempdir().unwrap();
    let directory = project.path().join("assets/ui");
    std::fs::create_dir_all(&directory).unwrap();
    let stylesheet = directory.join("theme.css");
    std::fs::write(&stylesheet, ".root { color: white; }").unwrap();
    let document = directory.join("main.html");
    assert_eq!(
        resolve_linked_stylesheet_file(project.path(), &document, " theme.css ").unwrap(),
        stylesheet
    );
    assert_eq!(
        read_linked_stylesheet(project.path().to_str().unwrap(), &document, "theme.css").unwrap(),
        ".root { color: white; }"
    );
    for href in [
        "https://example.com/theme.css",
        "theme.css?mode=dark",
        "main.html",
    ] {
        assert!(matches!(
            resolve_linked_stylesheet_file(project.path(), &document, href),
            Err(LinkedStylesheetError::InvalidHref)
        ));
    }
}

#[cfg(unix)]
#[test]
fn linked_stylesheet_rejects_a_symlink_outside_the_project() {
    let project = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    let external_css = external.path().join("theme.css");
    std::fs::write(&external_css, ".root {}").unwrap();
    std::os::unix::fs::symlink(&external_css, project.path().join("theme.css")).unwrap();
    assert!(matches!(
        resolve_linked_stylesheet_file(
            project.path(),
            &project.path().join("main.html"),
            "theme.css"
        ),
        Err(LinkedStylesheetError::OutsideProject)
    ));
}
