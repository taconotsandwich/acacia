//! Editor play stages a project's `[bundle]` payload into the project's
//! editor state directory, and the managed `Application.NativeLibraryDirectory`
//! has to name that same directory.
//!
//! This drives the real `enter()` instead of the FFI in isolation because the
//! failure it guards against only appears end to end: the staged paths used to
//! be published as a world resource, so the getter answered from whatever world
//! the scripting thread happened to have bound and otherwise fell through to the
//! editor bundle's `Contents/Frameworks` -- a directory nothing ever stages, so
//! a script's `dlopen` failed pointing at a plausible path to nothing.
//!
//! It gets its own test binary because the staged paths are process state for
//! the life of the session: two play sessions running at once would answer for
//! each other.

use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use std::path::{Path, PathBuf};

use acacia_editor_play::{PlayModeBackend, PlaySessionStart};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;
use acacia_paths::AcaciaPaths;
use acacia_scripting_ffi::ffi::application::{
    acacia_application_native_library_directory, acacia_application_native_resource_directory,
};

/// Where `enter` stages the payload, relative to the project's editor state.
const NATIVE_PAYLOAD_DIRECTORY: &str = "play-native-payload";

const RESOURCE_FILE: &str = "Segmenter.mlmodelc";

/// A project declaring the payload shape the bug was reported against: one
/// native library plus one resource, both project-relative.
fn write_project(project: &Path, library_file: &str) {
    std::fs::create_dir_all(project.join("assets/worlds")).unwrap();
    std::fs::create_dir_all(project.join("native")).unwrap();
    std::fs::write(project.join("native").join(library_file), b"payload-library").unwrap();
    std::fs::write(project.join("native").join(RESOURCE_FILE), b"payload-model").unwrap();
    std::fs::write(
        project.join("acacia.toml"),
        format!(
            r#"[project]
name = "native-payload"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[[bundle.native_library]]
source = "native/{library}"

[[bundle.resource]]
source = "native/{resource}"
"#,
            library = library_file,
            resource = RESOURCE_FILE,
        ),
    )
    .unwrap();
}

fn authored_world() -> NodeFile {
    toml::from_str(&format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000dd"
name = "NativePayload"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-0000000000d1"
name = "Probe"
dimension = "3d"
order = 0
"#
    ))
    .expect("authored world parses")
}

/// Read one of the managed getters exactly as the C# side does: size first,
/// then fill. An empty answer reports zero rather than a required length.
fn read_native_path(reader: unsafe extern "C" fn(*mut u8, i32) -> i32) -> PathBuf {
    // SAFETY: `reader` is only ever `acacia_application_native_library_directory` or
    // `acacia_application_native_resource_directory`, whose contracts allow a null `out_buf`
    // (with capacity `0`) to ask for the required length without writing anything.
    let required = unsafe { reader(std::ptr::null_mut(), 0) };
    if required == 0 {
        return PathBuf::new();
    }
    assert!(required < 0, "sizing call must report the required length");
    let mut bytes = vec![0_u8; (-required) as usize];
    // SAFETY: `bytes` is a live, writable `Vec` of exactly `-required` bytes, the length the sizing
    // call reported, and `bytes.len()` is passed as `out_capacity`, so the getter writes only
    // inside it.
    let written = unsafe { reader(bytes.as_mut_ptr(), bytes.len() as i32) };
    assert_eq!(written as usize, bytes.len());
    PathBuf::from(std::str::from_utf8(&bytes).unwrap())
}

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
}

#[test]
fn play_publishes_the_directory_it_staged_the_payload_into() {
    initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    let library_file = acacia_dylib::dylib_filename("payload_probe");
    write_project(&project, &library_file);
    let mut write = acacia_asset::ProjectImportStore::begin_write(&project).unwrap();
    let _ = write.manifest_mut(&acacia_asset::ImportTarget::editor());
    write.commit().unwrap();

    let user_paths = AcaciaPaths::from_root(temp.path().join("user"));
    let payload_dir = user_paths
        .project_state_dir(&project)
        .join("editor")
        .join(NATIVE_PAYLOAD_DIRECTORY);

    let mut backend = RuntimePlayBackend::new(&[]).with_user_paths(user_paths);
    backend
        .enter(PlaySessionStart::new(&authored_world(), &project))
        .expect("entering play on a project declaring a bundle payload must succeed");

    assert!(
        payload_dir.join(&library_file).is_file(),
        "the declared native library must be staged into {}",
        payload_dir.display()
    );
    assert!(
        payload_dir.join(RESOURCE_FILE).is_file(),
        "the declared resource must be staged into {}",
        payload_dir.display()
    );
    assert_eq!(
        read_native_path(acacia_application_native_library_directory),
        payload_dir,
        "a script asking for its native library must be sent to the staged payload"
    );
    assert_eq!(
        read_native_path(acacia_application_native_resource_directory),
        payload_dir,
        "a script asking for its native resources must be sent to the staged payload"
    );

    backend.exit().expect("exiting play should succeed");
    assert!(!backend.is_active());
    assert_ne!(
        read_native_path(acacia_application_native_library_directory),
        payload_dir,
        "the staged directory belongs to the session and must not outlive it"
    );
}
