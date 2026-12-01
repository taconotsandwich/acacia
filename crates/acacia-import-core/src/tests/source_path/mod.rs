use super::*;

#[test]
fn inputs_are_confined_to_canonical_asset_root() {
    let project = tempfile::tempdir().unwrap();
    let project = project.path().canonicalize().unwrap();
    let asset_root = project.join("assets");
    std::fs::create_dir(&asset_root).unwrap();
    let inside = asset_root.join("inside.bin");
    let outside = project.join("outside.bin");
    std::fs::write(&inside, b"inside").unwrap();
    std::fs::write(&outside, b"outside").unwrap();

    assert_eq!(
        canonical_source_input(&inside, &asset_root, "model asset root", "model input").unwrap(),
        inside
    );
    assert!(canonical_source_input(&outside, &asset_root, "model asset root", "model input").is_err());
    assert!(canonical_source_input(&asset_root, &asset_root, "model asset root", "model input").is_err());
}

#[cfg(unix)]
#[test]
fn inputs_must_be_regular_files() {
    let project = tempfile::tempdir().unwrap();
    let asset_root = project.path().canonicalize().unwrap();
    let socket = asset_root.join("input.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();

    let error = canonical_source_input(&socket, &asset_root, "model asset root", "model input")
        .expect_err("socket is not a regular source input");
    assert!(error.to_string().contains("must be a regular file"));
}
