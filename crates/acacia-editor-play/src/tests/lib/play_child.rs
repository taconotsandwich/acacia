use std::path::Path;

use acacia_inspection::{InspectionRequest, InspectionUnavailable, PlaySessionId};
#[cfg(unix)]
use acacia_rhi::{SharedMemoryHandle, SharedTextureMemory};

use crate::backend_contract;
use crate::frame_ring::FRAME_RING_SLOTS;
use crate::ipc_backend::CHILD_PATH_VAR;
use crate::play_child::reload_needs_restart;
use crate::{FrameDescriptor, PlayChild, PlayError, PlayModeBackend, PlayViewport, SharedFrameSlots};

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
        .enter(&backend_contract::minimal_world(), project.path())
        .expect_err("non-default build features without a published image must fail");
    assert!(
        matches!(error, PlayError::NativeScriptsNotBuilt { .. }),
        "expected NativeScriptsNotBuilt, got {error:?}"
    );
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
        .enter(&backend_contract::minimal_world(), project.path())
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
        .enter(&backend_contract::minimal_world(), project.path())
        .expect_err("starting PlayChild must forward queued frame slots and surface refusals");
    assert!(
        matches!(error, PlayError::FramesNotShared(_)),
        "expected FramesNotShared, got {error:?}"
    );
}
