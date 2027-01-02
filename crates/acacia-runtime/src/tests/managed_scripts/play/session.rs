use std::cell::Cell;

use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore, ScriptTypeMap};
use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};

use crate::managed_scripts::play::session::{
    ManagedPlaySessionOwner, ManagedWebRuntimeResource, activate_managed_play_generation, begin_managed_play_session,
    invoke_managed_play_administration,
};
use crate::managed_scripts::play::{
    ManagedPlayError, ManagedScriptRetrySnapshot, cleanup_loaded_managed_play_setup, teardown_managed_play,
};

use super::{entity_bits, install_test_dispatch};

thread_local! {
    static GENERATION_BEGIN_CALLS: Cell<usize> = const { Cell::new(0) };
    static GENERATION_BEGIN_STATUS: Cell<i32> = const { Cell::new(0) };
    static GENERATION_BEGIN_EXIT_CALLS: Cell<usize> = const { Cell::new(0) };
    static GENERATION_BEGIN_EXIT_STATUS: Cell<i32> = const { Cell::new(0) };
    static GENERATION_EXIT_CALLS: Cell<usize> = const { Cell::new(0) };
    static GENERATION_EXIT_STATUS: Cell<i32> = const { Cell::new(0) };
}

extern "C" fn generation_test_enter(
    _buf_ptr: *const u8,
    _buf_len: i32,
    _out_buf_ptr: *mut *mut u8,
    _out_buf_len: *mut i32,
) -> i32 {
    0
}

extern "C" fn generation_test_begin() -> i32 {
    GENERATION_BEGIN_CALLS.with(|calls| calls.set(calls.get() + 1));
    GENERATION_BEGIN_STATUS.with(Cell::get)
}

extern "C" fn generation_test_begin_exit() -> i32 {
    GENERATION_BEGIN_EXIT_CALLS.with(|calls| calls.set(calls.get() + 1));
    GENERATION_BEGIN_EXIT_STATUS.with(Cell::get)
}

extern "C" fn generation_test_exit() -> i32 {
    GENERATION_EXIT_CALLS.with(|calls| calls.set(calls.get() + 1));
    GENERATION_EXIT_STATUS.with(Cell::get)
}

extern "C" fn generation_test_free(_ptr: *mut u8) {}

pub(super) fn reset_generation_test_callbacks() {
    GENERATION_BEGIN_CALLS.with(|calls| calls.set(0));
    GENERATION_BEGIN_STATUS.with(|status| status.set(0));
    GENERATION_BEGIN_EXIT_CALLS.with(|calls| calls.set(0));
    GENERATION_BEGIN_EXIT_STATUS.with(|status| status.set(0));
    GENERATION_EXIT_CALLS.with(|calls| calls.set(0));
    GENERATION_EXIT_STATUS.with(|status| status.set(0));
}

pub(super) fn set_begin_exit_status(code: i32) {
    GENERATION_BEGIN_EXIT_STATUS.with(|status| status.set(code));
}

pub(super) fn set_exit_status(code: i32) {
    GENERATION_EXIT_STATUS.with(|status| status.set(code));
}

fn prepare_test_generation(world: &mut acacia_ecs::World) -> u64 {
    let owner = begin_managed_play_session().expect("begin managed play test generation");
    world.insert_resource(ManagedPlaySessionOwner::new(owner));
    world.insert_resource(ManagedWebRuntimeResource);
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: generation_test_enter,
        begin_generation: generation_test_begin,
        begin_exit: generation_test_begin_exit,
        exit: generation_test_exit,
        free: generation_test_free,
    });
    if world.get_resource::<ManagedScriptStore>().is_none() {
        world.insert_resource(ManagedScriptStore::new());
    }
    world.insert_resource(acacia_script_cs::systems::ScriptDispatchIndex::empty(0));
    install_test_dispatch(world);
    owner
}

fn activate_prepared_test_generation(
    world: &mut acacia_ecs::World,
) -> Result<(), crate::managed_scripts::play::session::BeginGenerationError> {
    acacia_script_cs::ffi::world_ptr::enter_world(world, activate_managed_play_generation).expect("no world is bound")
}

pub(super) fn start_test_generation(world: &mut acacia_ecs::World) -> u64 {
    let owner = prepare_test_generation(world);
    activate_prepared_test_generation(world).expect("activate managed play test generation");
    owner
}

pub(super) fn register_generation_test_script(world: &mut acacia_ecs::World, script_type_id: ScriptTypeId) {
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        script_type_id,
        "Game.GenerationScript".to_string(),
        0x889b_f4eb_3dbf_c7f3,
        CallbackMask::NONE,
    );
    world.insert_resource(script_types);
}

pub(super) fn attach_generation_test_script(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    gc_handle: u64,
) -> u64 {
    let status = acacia_script_cs::ffi::world_ptr::enter_world(world, |_| {
        acacia_script_cs::ffi::script::acacia_script_attach(
            acacia_script_cs::types::FfiEntity(entity_bits(entity)),
            acacia_script_cs::types::FfiScriptTypeId(script_type_id.value()),
            acacia_script_cs::types::FfiGCHandle(gc_handle),
        )
    })
    .expect("no world is bound");
    assert_eq!(status, acacia_script_cs::StatusCode::Ok);
    world
        .resource::<ManagedScriptStore>()
        .get(entity, script_type_id)
        .expect("attached generation test script")
        .attachment_identity()
}

extern "C" fn world_context_probe() -> i32 {
    i32::from(acacia_script_cs::ffi::world_ptr::current_world_address().is_some())
}

#[test]
fn managed_play_administration_owns_world_context_for_the_operation() {
    let mut world = acacia_ecs::World::new();
    let world_address = &raw const world as usize;

    assert_eq!(acacia_script_cs::ffi::world_ptr::current_world_address(), None);
    assert_eq!(
        invoke_managed_play_administration(&mut world, world_context_probe)
            .expect("invoke managed play administration"),
        1
    );
    assert_ne!(
        acacia_script_cs::ffi::world_ptr::current_world_address(),
        Some(world_address)
    );
    assert_eq!(acacia_script_cs::ffi::world_ptr::current_world_address(), None);
}

#[test]
fn managed_play_administration_rejects_reentrant_world_context() {
    let mut world = acacia_ecs::World::new();
    let world_address = &raw const world as usize;
    acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |scope| {
        scope.with_mut(|world| {
            let error = invoke_managed_play_administration(world, world_context_probe).unwrap_err();
            assert!(matches!(
                error,
                crate::ManagedPlayShutdownError::WorldContextUnavailable
            ));
        });
        assert_eq!(
            acacia_script_cs::ffi::world_ptr::current_world_address(),
            Some(world_address)
        );
    })
    .expect("no world is bound");
    assert_eq!(acacia_script_cs::ffi::world_ptr::current_world_address(), None);
}

#[test]
fn failed_exit_retries_then_allows_a_second_managed_generation() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    reset_generation_test_callbacks();
    GENERATION_EXIT_STATUS.with(|status| status.set(37));

    let mut world = acacia_ecs::World::new();
    let first_owner = start_test_generation(&mut world);
    let live_entity = world.spawn();
    let placeholder_entity = world.spawn();
    let live_type = ScriptTypeId::from_raw_unchecked(11);
    let placeholder_type = ScriptTypeId::from_raw_unchecked(12);
    register_generation_test_script(&mut world, live_type);
    let first_attachment = attach_generation_test_script(&mut world, live_entity, live_type, 101);
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            placeholder_entity,
            placeholder_type,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(0), entity_bits(placeholder_entity), CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .expect("insert generation-one placeholder");
    acacia_scripting_core::managed_component::attach(&mut world, placeholder_entity, placeholder_type, true);

    let error = teardown_managed_play(&mut world).unwrap_err();
    assert!(matches!(
        error,
        ManagedPlayError::ShutdownSequence(crate::ManagedPlayShutdownError::ExitFailed { code: 37 })
    ));
    assert_eq!(world.resource::<ManagedPlaySessionOwner>().id, first_owner);
    assert!(world.get_resource::<ManagedWebRuntimeResource>().is_some());
    assert!(world.resource::<ManagedScriptStore>().is_empty());
    assert!(
        world
            .get_resource::<acacia_script_cs::systems::ScriptDispatchIndex>()
            .is_none()
    );

    GENERATION_EXIT_STATUS.with(|status| status.set(0));
    assert_eq!(teardown_managed_play(&mut world).unwrap(), 0);
    let second_owner = start_test_generation(&mut world);
    assert_ne!(second_owner, first_owner);
    register_generation_test_script(&mut world, live_type);
    let second_attachment = attach_generation_test_script(&mut world, live_entity, live_type, 202);
    assert_ne!(second_attachment, first_attachment);
    assert!(
        !world
            .resource::<ManagedScriptStore>()
            .contains(placeholder_entity, placeholder_type)
    );
    assert_eq!(teardown_managed_play(&mut world).unwrap(), 1);
    assert!(world.get_resource::<ManagedPlaySessionOwner>().is_none());
    assert!(world.get_resource::<ManagedWebRuntimeResource>().is_none());
    assert_eq!(GENERATION_BEGIN_CALLS.with(Cell::get), 2);
    assert_eq!(GENERATION_BEGIN_EXIT_CALLS.with(Cell::get), 3);
    assert_eq!(GENERATION_EXIT_CALLS.with(Cell::get), 3);
}

#[test]
fn failed_begin_exit_preserves_the_generation_for_retry() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    reset_generation_test_callbacks();

    let mut world = acacia_ecs::World::new();
    let owner = start_test_generation(&mut world);
    let entity = world.spawn();
    let script_type_id = ScriptTypeId::from_raw_unchecked(21);
    register_generation_test_script(&mut world, script_type_id);
    attach_generation_test_script(&mut world, entity, script_type_id, 303);
    GENERATION_BEGIN_EXIT_STATUS.with(|status| status.set(43));

    let error = teardown_managed_play(&mut world).unwrap_err();
    assert!(matches!(
        error,
        ManagedPlayError::BeginShutdown(crate::ManagedPlayShutdownError::BeginExitFailed { code: 43 })
    ));
    assert_eq!(world.resource::<ManagedPlaySessionOwner>().id, owner);
    assert_eq!(
        world
            .resource::<ManagedScriptStore>()
            .get(entity, script_type_id)
            .expect("retained script")
            .slot()
            .gc_handle,
        303
    );
    assert_eq!(GENERATION_EXIT_CALLS.with(Cell::get), 0);

    GENERATION_BEGIN_EXIT_STATUS.with(|status| status.set(0));
    assert_eq!(teardown_managed_play(&mut world).unwrap(), 1);
    assert!(world.get_resource::<ManagedPlaySessionOwner>().is_none());
    assert_eq!(GENERATION_EXIT_CALLS.with(Cell::get), 1);
}

#[test]
fn failed_begin_generation_uses_loader_cleanup_and_allows_retry() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    reset_generation_test_callbacks();

    let mut world = acacia_ecs::World::new();
    let retry_snapshot = ManagedScriptRetrySnapshot::capture(&world);
    let failed_owner = prepare_test_generation(&mut world);
    GENERATION_BEGIN_STATUS.with(|status| status.set(47));

    let error = activate_prepared_test_generation(&mut world).unwrap_err();
    assert!(matches!(
        error,
        crate::managed_scripts::play::session::BeginGenerationError::BeginGenerationFailed { code: 47 }
    ));
    assert_eq!(world.resource::<ManagedPlaySessionOwner>().id, failed_owner);
    cleanup_loaded_managed_play_setup(&mut world, &retry_snapshot)
        .expect("loader cleanup after begin-generation failure");

    GENERATION_BEGIN_STATUS.with(|status| status.set(0));
    let succeeding_owner = start_test_generation(&mut world);
    assert_ne!(succeeding_owner, failed_owner);
    assert_eq!(teardown_managed_play(&mut world).unwrap(), 0);
    assert_eq!(GENERATION_BEGIN_CALLS.with(Cell::get), 2);
}

#[cfg(all(feature = "acacia-ui", feature = "test-support"))]
mod ui_listeners {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use acacia_ecs::World;
    use acacia_loader::loader::{AssetLoader, LoadContext};
    use acacia_ui_api::{UIDispatchOutcome, UIListenerCall, UIListenerCallback, UIListenerHostKind, UIListenerOptions};
    use acacia_ui_mount::UIDocumentStore;
    use acacia_ui_mount::systems::canvas_sync::{UICanvasBuildConfig, build_canvas_state_from_doc};

    use crate::managed_scripts::play::session::reset_native_play_administrative_state;

    /// A listener that counts its release.
    struct Counted {
        owner: UIListenerHostKind,
        released: Arc<AtomicUsize>,
    }

    impl UIListenerCallback for Counted {
        fn call(&self, _: &mut World, _: UIListenerCall<'_>, _: &mut UIDispatchOutcome) {}

        fn owner(&self) -> UIListenerHostKind {
            self.owner
        }
    }

    impl Drop for Counted {
        fn drop(&mut self) {
            self.released.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn the_administrative_reset_drops_every_managed_ui_listener_and_keeps_the_rest() {
        use acacia_ui_core::node_document::{UIElementNode, UINode, UINodeDocument, UINodeKind, UISourceLocation};
        use uuid::Uuid;

        let doc_src = UISourceLocation {
            document: "reset.html".into(),
            line: 1,
        };
        let html_id = Uuid::from_u128(1);
        let body_id = Uuid::from_u128(2);
        let btn_id = Uuid::from_u128(3);
        let txt_id = Uuid::from_u128(4);
        let digest = acacia_ui_api::merge_authoring_fragments(&[acacia_ui_core::core_authoring_fragment()])
            .unwrap()
            .digest();
        let ui_doc = UINodeDocument {
            root: html_id,
            nodes: vec![
                UINode {
                    id: html_id,
                    parent: None,
                    instance: None,
                    source: doc_src.clone(),
                    kind: UINodeKind::Element(UIElementNode {
                        tag: "html".into(),
                        dom_id: None,
                        classes: Vec::new(),
                        local_id: None,
                        attributes: Vec::new(),
                        inline_style_css: None,
                        is_select_picker: false,
                        children: vec![body_id],
                    }),
                },
                UINode {
                    id: body_id,
                    parent: Some(html_id),
                    instance: None,
                    source: doc_src.clone(),
                    kind: UINodeKind::Element(UIElementNode {
                        tag: "body".into(),
                        dom_id: None,
                        classes: Vec::new(),
                        local_id: None,
                        attributes: Vec::new(),
                        inline_style_css: None,
                        is_select_picker: false,
                        children: vec![btn_id],
                    }),
                },
                UINode {
                    id: btn_id,
                    parent: Some(body_id),
                    instance: None,
                    source: doc_src.clone(),
                    kind: UINodeKind::Element(UIElementNode {
                        tag: "button".into(),
                        dom_id: Some("go".into()),
                        classes: Vec::new(),
                        local_id: None,
                        attributes: Vec::new(),
                        inline_style_css: None,
                        is_select_picker: false,
                        children: vec![txt_id],
                    }),
                },
                UINode {
                    id: txt_id,
                    parent: Some(btn_id),
                    instance: None,
                    source: doc_src,
                    kind: UINodeKind::Text("Go".into()),
                },
            ],
            instances: Vec::new(),
            styles: Vec::new(),
            binding_slots: Vec::new(),
            bindings: Vec::new(),
            item_templates: Vec::new(),
            item_bindings: Vec::new(),
            collection_views: Vec::new(),
            tables: Vec::new(),
            collection_fields: Vec::new(),
            packages: Vec::new(),
            package_elements: Vec::new(),
            manifest_digest: digest,
            source_document: "reset.html".into(),
        };
        let compiled = ui_doc.to_node_asset().unwrap();
        let bytes = acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&compiled)).unwrap();
        let id = acacia_core::AssetId::new();
        let document = acacia_node::NodeAssetLoader
            .load(&bytes, &mut LoadContext::new(id))
            .unwrap();
        let config = UICanvasBuildConfig {
            mode: acacia_ui_mount::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui_mount::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_layer: acacia_app::SortLayer::new(0),
            sort_order: acacia_app::SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution: [320.0, 240.0],
            screen_match_mode: acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        };
        let mut world = World::new();
        let canvas = world.spawn();
        let mut state = build_canvas_state_from_doc(&mut world, canvas, &document, None, config);
        let element = state.element_handle(&world, "go").unwrap();
        let options = UIListenerOptions::default()
            .with_capture(false)
            .with_passive(false)
            .with_once(false);
        let managed = Arc::new(AtomicUsize::new(0));
        let rust = Arc::new(AtomicUsize::new(0));
        for (owner, released) in [
            (UIListenerHostKind::Managed, &managed),
            (UIListenerHostKind::Managed, &managed),
            (UIListenerHostKind::Rust, &rust),
        ] {
            let listener = Arc::new(Counted {
                owner,
                released: Arc::clone(released),
            });
            state
                .add_event_listener(&mut world, element, "click", options, listener)
                .unwrap();
        }
        let mut store = UIDocumentStore::new();
        store.insert(canvas, state);
        world.insert_resource(store);

        reset_native_play_administrative_state(&mut world).unwrap();

        assert_eq!(managed.load(Ordering::SeqCst), 2);
        assert_eq!(rust.load(Ordering::SeqCst), 0);
    }
}
