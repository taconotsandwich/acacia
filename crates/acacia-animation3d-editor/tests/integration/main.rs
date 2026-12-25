extern crate acacia_animation3d_editor;

use acacia_animation_core::AnimationNodeId;
use acacia_animation3d::AnimationRuntimePlugin;
use acacia_animation3d::graph::descriptor::{AnimationGraphDescriptor, AnimationNodeDescriptor, compile_descriptor};
use acacia_animation3d::inspection::{ANIMATION3D_INSPECTION_DOMAIN, ANIMATOR_INSPECTION_PAYLOAD, AnimatorInspection};
use acacia_binary::typed_payload;
use acacia_core::AssetId;
use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_play::{PlayModeBackend, PlaySessionStart};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_inspection::{InspectionRequest, InspectionTransport};
use acacia_loader::Handle;

#[cfg(all(feature = "host", feature = "graph"))]
mod host;
// The Animation panel in the editor shell, which registers with the shell from
// this crate's `shell` module.
#[cfg(all(feature = "shell", feature = "animation2d"))]
mod shell;
#[cfg(feature = "world-view")]
mod world_view;

#[test]
fn editor_play_consumes_runtime_animator_provider_through_transport_port() {
    initialize_editor_registry();
    let graph = compile_descriptor(&AnimationGraphDescriptor {
        skeleton_id: AssetId::new(),
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: vec![AnimationNodeDescriptor::RestPose { id: AnimationNodeId(1) }],
        output: AnimationNodeId(1),
        source_nodes: Vec::new(),
    })
    .unwrap();
    let revision = acacia_animation3d::engine::graph_revision(&graph).unwrap();
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, graph));

    let project = acacia_editor_runtime::test_support::TestProjectDir::new();
    let mut backend = RuntimePlayBackend::new(&[])
        .with_inspection_provider(acacia_animation3d::inspection::AnimatorInspectionProvider);
    backend
        .enter(PlaySessionStart::new(&minimal_world(), project.path()))
        .expect("enter play session");
    let play_session = backend.play_session_mut().expect("active play session");
    play_session.app_mut().add_plugin(AnimationRuntimePlugin);
    let entity = play_session.world_mut().spawn();
    let entity_id = play_session.world_mut().assign_id(entity);
    play_session
        .world_mut()
        .add_component(entity, acacia_animation3d::engine::animator_from_graph_handle(handle));
    backend.step(1).expect("step play session");

    let session_id = InspectionTransport::session(&backend).expect("active inspection session");
    let snapshot = InspectionTransport::capture(
        &mut backend,
        InspectionRequest {
            session: session_id,
            domain: ANIMATION3D_INSPECTION_DOMAIN.to_owned(),
            query: Vec::new(),
        },
    )
    .expect("capture animator through InspectionTransport");
    assert_eq!(snapshot.session, session_id);
    let record = snapshot
        .records
        .iter()
        .find(|record| record.identity.entity == entity_id)
        .expect("animator record for entity");
    let reading: AnimatorInspection = typed_payload::decode(ANIMATOR_INSPECTION_PAYLOAD, &record.payload).unwrap();
    assert_eq!(reading.graph_revision, Some(revision));
    backend.exit().expect("exit play session");
}

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_registry| {
        acacia_animation3d_editor::register(_registry);
        #[cfg(feature = "graph")]
        acacia_graph_editor::register(_registry);
        #[cfg(feature = "shell")]
        acacia_editor_ui::register(_registry);
    });
}
