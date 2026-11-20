#[cfg(unix)]
use super::*;

#[test]
#[cfg(unix)]
fn declared_sources_resolve_internal_links_and_reject_external_links() {
    use std::os::unix::fs::symlink;
    let project = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    write(&project.path().join("real/lib.so"), "inside");
    write(&outside.path().join("lib.so"), "outside");
    symlink("real/lib.so", project.path().join("internal.so")).unwrap();
    symlink("real", project.path().join("directory")).unwrap();
    symlink(outside.path(), project.path().join("external")).unwrap();
    for source in ["internal.so", "directory/lib.so"] {
        assert_eq!(
            std::fs::read_to_string(
                declared_source_path(project.path(), "library", source).unwrap()
            )
            .unwrap(),
            "inside"
        );
    }
    let error = declared_source_path(project.path(), "library", "external/lib.so").unwrap_err();
    assert!(error.to_string().contains("external/lib.so"));
}

#[test]
#[cfg(unix)]
fn resource_tree_validates_nested_links_before_copying() {
    use std::os::unix::fs::symlink;
    let project = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let output = TempDir::new().unwrap();
    write(&project.path().join("tree/real"), "internal");
    write(&outside.path().join("secret"), "external");
    symlink("real", project.path().join("tree/alias")).unwrap();
    let bundle = BundleSection {
        resources: vec![resource("tree", Some("payload"))],
        ..Default::default()
    };
    stage_resources(
        project.path(),
        &bundle,
        "linux",
        output.path(),
        &mut StagedDestinations::new("linux"),
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(output.path().join("payload/alias")).unwrap(),
        "internal"
    );
    symlink(
        outside.path().join("secret"),
        project.path().join("tree/external"),
    )
    .unwrap();
    let clean = output.path().join("clean");
    let error = stage_resources(
        project.path(),
        &bundle,
        "linux",
        &clean,
        &mut StagedDestinations::new("linux"),
    )
    .unwrap_err();
    assert!(error.to_string().contains("external"));
    assert!(
        !clean.exists(),
        "validate the whole tree before writing its contents"
    );
    std::fs::remove_file(project.path().join("tree/external")).unwrap();
    symlink(".", project.path().join("tree/cycle")).unwrap();
    assert!(
        stage_resources(
            project.path(),
            &bundle,
            "linux",
            &clean,
            &mut StagedDestinations::new("linux")
        )
        .unwrap_err()
        .to_string()
        .contains("cycle")
    );
}
