use super::*;
use std::os::unix::fs::PermissionsExt;

fn fixture() -> (tempfile::TempDir, PlayImageBuild) {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(
        temp.path().join("acacia.toml"),
        "[project]\nname = \"publication\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let build = PlayImageBuild::generate(temp.path(), &[], None, false, false).unwrap();
    std::fs::create_dir_all(build.binary.parent().unwrap()).unwrap();
    (temp, build)
}

fn emitter(build: &PlayImageBuild, body: &str) {
    std::fs::write(&build.binary, format!("#!/bin/sh\nif [ \"$1\" = --emit-editor-declarations ]; then printf '%s' '{{}}' > \"$2\"; exit 0; fi\n{body}\n")).unwrap();
    std::fs::set_permissions(&build.binary, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn failed_or_invalid_metadata_preserves_the_published_image() {
    let (temp, build) = fixture();
    emitter(
        &build,
        "printf '%s' '{\"schema\":1,\"abi_revision\":1,\"scripts\":[],\"data\":[]}' > \"$2\"",
    );
    let first = build.publish().unwrap();
    let descriptor = std::fs::read(build.root.join("current.json")).unwrap();
    for body in ["exit 2", "printf '%s' 'invalid json' > \"$2\""] {
        emitter(&build, body);
        assert!(build.publish().is_err());
        assert_eq!(
            std::fs::read(build.root.join("current.json")).unwrap(),
            descriptor
        );
        assert_eq!(
            ProjectPlayImage::load(temp.path()).unwrap().executable,
            first.executable
        );
    }
}

#[test]
fn a_descriptor_cannot_select_an_executable_outside_its_project_images() {
    let (temp, build) = fixture();
    emitter(
        &build,
        "printf '%s' '{\"schema\":1,\"abi_revision\":1,\"scripts\":[],\"data\":[]}' > \"$2\"",
    );
    let mut image = build.publish().unwrap();
    ProjectPlayImage::load(temp.path()).unwrap();
    let outside = temp.path().join("outside");
    std::fs::write(&outside, "outside executable").unwrap();
    let link = image.executable.with_file_name("redirect");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    image.executable = link;
    std::fs::write(
        build.root.join("current.json"),
        serde_json::to_vec(&image).unwrap(),
    )
    .unwrap();
    assert!(ProjectPlayImage::load(temp.path()).is_err());
}

#[test]
fn server_metadata_does_not_replace_the_client_play_image() {
    let (temp, mut build) = fixture();
    emitter(
        &build,
        "printf '%s' '{\"schema\":1,\"abi_revision\":1,\"scripts\":[],\"data\":[]}' > \"$2\"",
    );
    let client = build.publish().unwrap();
    build.server = true;
    emitter(&build, "printf '%s' '{\"schema\":1,\"abi_revision\":1,\"scripts\":[],\"data\":[]}' > \"$2\"\nexit 0");
    let server = build.publish().unwrap();
    assert_ne!(client.executable, server.executable);
    assert_eq!(
        ProjectPlayImage::load(temp.path()).unwrap().executable,
        client.executable
    );
}

#[test]
fn failed_reexport_of_the_same_executable_preserves_both_current_documents() {
    let (temp, build) = fixture();
    let state = temp.path().join("export-state");
    std::fs::write(&state, "valid").unwrap();
    let source = format!(
        r##"#!/bin/sh
if [ "$1" = --emit-script-manifests ]; then
    printf '%s' '{{"schema":1,"abi_revision":1,"scripts":[],"data":[]}}' > "$2"
    exit 0
fi
case "$(cat {state:?})" in
    valid) printf '%s' '{{}}' > "$2" ;;
    invalid) printf '%s' 'invalid json' > "$2" ;;
    bad-dimension) printf '%s' '{{"nodeCreations":[{{"id":"bad","menuPath":"Create/Bad","displayName":"Bad","dimension":"4d","iconId":"","order":0,"placement":"none"}}]}}' > "$2" ;;
    failure) exit 2 ;;
    skip) exit 0 ;;
esac
"##,
        state = state.to_str().unwrap(),
    );
    std::fs::write(&build.binary, source).unwrap();
    std::fs::set_permissions(&build.binary, std::fs::Permissions::from_mode(0o755)).unwrap();
    let first = build.publish().unwrap();
    let descriptor = std::fs::read(build.root.join("current.json")).unwrap();
    let scripts = std::fs::read(&first.manifest).unwrap();
    let declarations = std::fs::read(&first.editor_declarations).unwrap();
    for state_value in ["invalid", "skip", "failure", "bad-dimension"] {
        std::fs::write(&state, state_value).unwrap();
        assert!(build.publish().is_err(), "{state_value}");
        assert_eq!(
            std::fs::read(build.root.join("current.json")).unwrap(),
            descriptor
        );
        assert_eq!(std::fs::read(&first.manifest).unwrap(), scripts);
        assert_eq!(
            std::fs::read(&first.editor_declarations).unwrap(),
            declarations
        );
        assert_eq!(
            ProjectPlayImage::load(temp.path()).unwrap().executable,
            first.executable
        );
    }
}
