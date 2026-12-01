extern crate acacia_animation3d_editor;

use std::path::Path;

use acacia_animation3d::AnimationRuntimePlugin;
use acacia_animation3d::components::Animator3D;
use acacia_animation3d::graph::descriptor::{
    AnimationGraphDescriptor, AnimationNodeDescriptor, AnimationNodeId, compile_descriptor,
};
use acacia_animation3d::inspection::{ANIMATION3D_INSPECTION_DOMAIN, ANIMATOR_INSPECTION_PAYLOAD, AnimatorInspection};
use acacia_binary::typed_payload;
use acacia_core::AssetId;
use acacia_editor_play::PlayModeBackend;
use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_inspection::{InspectionRegistry, InspectionRequest, InspectionTransport};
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
fn the_image_links_its_package_inspection_provider() {
    let domains: Vec<String> = InspectionRegistry::from_linked()
        .domains()
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert!(
        domains.iter().any(|domain| domain == ANIMATION3D_INSPECTION_DOMAIN),
        "expected {ANIMATION3D_INSPECTION_DOMAIN} in linked providers, got {domains:?}"
    );
}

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
    let revision = graph.revision().unwrap();
    let handle = Handle::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(graph));

    let mut backend = RuntimePlayBackend::new(&[]).with_linked_inspection_providers();
    backend
        .enter(&minimal_world(), Path::new("."))
        .expect("enter play session");
    let play_session = backend.play_session_mut().expect("active play session");
    play_session.app_mut().add_plugin(AnimationRuntimePlugin);
    let entity = play_session.world_mut().spawn();
    let entity_id = play_session.world_mut().assign_id(entity);
    play_session
        .world_mut()
        .add_component(entity, Animator3D::from_graph_handle(handle));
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
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_animation3d_editor::register(&mut registry);
        #[cfg(feature = "graph")]
        acacia_graph_editor::register(&mut registry);
        #[cfg(feature = "shell")]
        acacia_editor_ui::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
