use std::path::{Path, PathBuf};

use acacia_asset::RuntimeRole;
use acacia_inspection::{InspectionRequest, InspectionUnavailable, PlaySessionId};
use acacia_project::{
    manifest::ProjectManifest,
    native_plugins::play_image::{ProjectPlayImage, image_root},
};
#[cfg(unix)]
use acacia_rhi::{SharedMemoryHandle, SharedTextureMemory};

use crate::backend_contract;
use crate::frame_ring::FRAME_RING_SLOTS;
use crate::ipc_backend::CHILD_PATH_VAR;
use crate::play_child::{project_executable, reload_needs_restart};
use crate::{FrameDescriptor, PlayChild, PlayError, PlayModeBackend, PlaySessionStart, PlayViewport, SharedFrameSlots};

#[cfg(unix)]
mod stand_in;

#[test]
fn editor_defers_child_selection_until_a_project_is_known() {
    let mut backend = PlayChild::new();
    assert!(!backend.is_active());
    assert!(!backend.scripts_loaded());
    assert_eq!(backend.target_frame_rate(), None);
    backend
        .set_viewport(PlayViewport {
            width: 320,
            height: 200,
            ..PlayViewport::default()
        })
        .unwrap();
    assert!(matches!(backend.step(1), Err(PlayError::NotActive)));
    assert!(matches!(backend.snapshot(), Err(PlayError::NotActive)));
    backend.exit().unwrap();
}

#[test]
fn a_new_instance_runs_one_more_game_and_starts_with_none() {
    let backend = PlayChild::new();

    let mut instance = backend.new_instance().expect("every game has a child of its own");

    assert!(!instance.is_active());
    assert!(!instance.scripts_loaded());
    assert!(matches!(instance.step(1), Err(PlayError::NotActive)));
    assert!(instance.new_instance().is_some());
}

#[test]
fn a_reload_restarts_the_child_only_for_a_new_executable() {
    let running = Path::new("/project/images/first/acacia-project-play");
    let rebuilt = Path::new("/project/images/second/acacia-project-play");

    assert!(
        !reload_needs_restart(Some(running), running),
        "with the same executable only C# changed, which reloads in place"
    );
    assert!(reload_needs_restart(Some(running), rebuilt));
    assert!(reload_needs_restart(None, running));
}

#[test]
fn nothing_can_be_inspected_before_a_child_is_selected() {
    let mut backend = PlayChild::new();

    assert_eq!(backend.inspection_session(), None);
    assert_eq!(
        backend.inspect(InspectionRequest {
            session: PlaySessionId::fresh(),
            domain: "fixture".to_owned(),
            query: Vec::new(),
        }),
        Err(InspectionUnavailable::NoSession)
    );
}

fn scratch_project(switches: &str) -> tempfile::TempDir {
    let project = tempfile::tempdir().expect("scratch project tempdir");
    std::fs::write(
        project.path().join("acacia.toml"),
        format!(
            "[project]\nname = \"play-child-test\"\n[engine.packages]\nenabled = []\n\
             [build.features]\n{switches}"
        ),
    )
    .expect("write acacia.toml");
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).expect("begin empty import store");
    let _ = write.manifest_mut(&acacia_asset::ImportTarget::editor());
    write.commit().expect("commit empty editor manifest");
    project
}

fn rejected_frame_slots(generation: u64) -> SharedFrameSlots {
    #[cfg(unix)]
    let memories = (0..=FRAME_RING_SLOTS)
        .map(|index| SharedTextureMemory {
            layout: vec![index as u8],
            handle: SharedMemoryHandle::Fd(tempfile::tempfile().expect("slot file").into()),
        })
        .collect();
    #[cfg(not(unix))]
    let memories = Vec::new();
    SharedFrameSlots {
        descriptor: FrameDescriptor::new(generation, 64, 32).expect("valid frame descriptor"),
        memories,
    }
}

#[test]
fn missing_project_play_image_reports_native_scripts_not_built() {
    let project = scratch_project("parallel = false\n");
    let mut backend = PlayChild::new();

    let error = backend
        .enter(PlaySessionStart::new(
            &backend_contract::minimal_world(),
            project.path(),
        ))
        .expect_err("non-default build features without a published image must fail");
    assert!(
        matches!(
            error,
            PlayError::NativeScriptsNotBuilt {
                role: RuntimeRole::Client,
                ..
            }
        ),
        "expected the client's NativeScriptsNotBuilt, got {error:?}"
    );
}

/// Publish an image as a build does into `root`, a role's folder of `project`,
/// with the fingerprint of that role's inputs and the engine of this editor,
/// the only one whose images it runs.
fn publish_image(project: &Path, root: &Path, name: &str, fingerprint: impl serde::Serialize) -> PathBuf {
    let directory = root.join("images").join(name);
    std::fs::create_dir_all(&directory).expect("image folder");
    for name in ["program", "scripts.json", "editor-declarations.json"] {
        std::fs::write(directory.join(name), "{}").expect("image file");
    }
    let receipt = serde_json::json!({
        "input_fingerprint": fingerprint,
        "executable": directory.join("program"),
        "manifest": directory.join("scripts.json"),
        "editor_declarations": directory.join("editor-declarations.json"),
        "project_root": project,
        "script_crates": [],
        "engine_source": {
            "root": acacia_paths::engine_source_root(),
            "identity": acacia_engine_identity::compiled(),
        }
    });
    std::fs::write(root.join("current.json"), receipt.to_string()).expect("image receipt");
    directory.join("program")
}

#[test]
fn each_role_runs_and_holds_its_own_published_image() {
    let scratch = scratch_project("parallel = false\n");
    let project = scratch.path().canonicalize().expect("project root");
    let manifest = ProjectManifest::load(&project).expect("project manifest");
    let root = image_root(&project);
    let client = publish_image(
        &project,
        &root,
        "fixture",
        ProjectPlayImage::fingerprint(&manifest).unwrap(),
    );
    let server = publish_image(
        &project,
        &root.join("server"),
        "fixture",
        ProjectPlayImage::server_fingerprint(&manifest).unwrap(),
    );

    for (role, expected) in [(RuntimeRole::Client, client), (RuntimeRole::Server, server)] {
        let (executable, lease) = project_executable(&project, role).expect("published image");
        assert_eq!(executable, expected.canonicalize().expect("published program"));
        assert!(lease.is_some(), "a running image must be kept from pruning");
    }
}

#[test]
fn a_server_never_falls_back_to_the_prebuilt_child() {
    let project = scratch_project("");

    let error =
        project_executable(project.path(), RuntimeRole::Server).expect_err("a server without its image must fail");

    assert!(
        matches!(
            &error,
            PlayError::NativeScriptsNotBuilt { project_root, role: RuntimeRole::Server, .. }
                if project_root == project.path()
        ),
        "expected the server's NativeScriptsNotBuilt, got {error:?}"
    );
}

#[test]
fn an_unreadable_plugin_crate_does_not_ask_either_role_for_a_build() {
    let project = scratch_project("[native_plugins]\nsample = { path = \"plugins/missing\", importers = false }\n");
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        let error = project_executable(project.path(), role).expect_err("the plugin crate is missing");
        assert!(
            !matches!(error, PlayError::NativeScriptsNotBuilt { .. }),
            "{role:?}: {error:?}"
        );
        assert!(error.to_string().contains("sample"), "{role:?}: {error}");
    }
}

#[test]
fn active_play_child_exposes_inspection_session_and_forwards_frame_slots() {
    assert!(
        std::env::var_os(CHILD_PATH_VAR).is_some(),
        "{CHILD_PATH_VAR} must be set to the compiled acacia-play-child binary"
    );
    let project = scratch_project("");
    let mut backend = PlayChild::new();
    backend
        .enter(PlaySessionStart::new(
            &backend_contract::minimal_world(),
            project.path(),
        ))
        .expect("default project must enter play using the configured play child");

    let session = backend
        .inspection_session()
        .expect("an active PlayChild session must expose its inspection session");
    assert_eq!(
        backend.inspect(InspectionRequest {
            session,
            domain: "missing".to_owned(),
            query: Vec::new(),
        }),
        Err(InspectionUnavailable::UnknownDomain {
            domain: "missing".to_owned(),
        })
    );
    let refused = backend
        .share_frame_slots(rejected_frame_slots(1))
        .expect_err("active PlayChild must forward frame slot sharing and surface refusals");
    assert!(
        matches!(refused, PlayError::FramesNotShared(_)),
        "expected FramesNotShared, got {refused:?}"
    );

    backend.exit().expect("exit active play child");
    assert_eq!(backend.inspection_session(), None);
}

#[test]
fn queued_frame_slots_are_forwarded_when_play_starts() {
    assert!(
        std::env::var_os(CHILD_PATH_VAR).is_some(),
        "{CHILD_PATH_VAR} must be set to the compiled acacia-play-child binary"
    );
    let project = scratch_project("");
    let mut backend = PlayChild::new();
    backend
        .share_frame_slots(rejected_frame_slots(2))
        .expect("frame slots queued before enter are retained");

    let error = backend
        .enter(PlaySessionStart::new(
            &backend_contract::minimal_world(),
            project.path(),
        ))
        .expect_err("starting PlayChild must forward queued frame slots and surface refusals");
    assert!(
        matches!(error, PlayError::FramesNotShared(_)),
        "expected FramesNotShared, got {error:?}"
    );
}
