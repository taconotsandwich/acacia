//! The layout handshake at the resolve seams: a type that resolves by name but
//! whose layout disagrees with the host's registration fails loudly at first
//! resolution instead of corrupting memory. In production the dispatcher's
//! unwind boundary catches the panic, logs it, and skips the script.
//!
//! In-process there is only one compilation graph, so the drift is staged with
//! two module-local types sharing one canonical name (the last `::` segment for
//! resources and events, the spelled `Component::name()` for components) but
//! different layouts - exactly what "built against different engine sources"
//! produces across a real plugin boundary.

use alloc::sync::Arc;

use acacia_ecs::{World, WorldAccess};

use crate::access::{EventAccessRegistry, ResourceAccessRegistry};
use crate::ctx::{ScriptCtx, ScriptSeams};

mod host_side {
    #[derive(Default)]
    pub struct Clash {
        pub value: u64,
        pub _pad: u64,
    }
    impl acacia_ecs::Resource for Clash {}

    pub struct ClashEvent {
        pub _a: u64,
        pub _b: u64,
    }
    impl acacia_ecs::Event for ClashEvent {}

    #[derive(Default, Clone)]
    pub struct ClashComponent(pub [u64; 2]);
    impl acacia_ecs::Component for ClashComponent {
        fn name() -> &'static str {
            "ClashComponent"
        }
    }
}

mod plugin_side {
    pub struct Clash {
        pub _v: u8,
    }
    impl acacia_ecs::Resource for Clash {}

    pub struct ClashEvent {
        pub _v: u8,
    }
    impl acacia_ecs::Event for ClashEvent {}

    #[derive(Default, Clone)]
    pub struct ClashComponent {
        pub _v: u8,
    }
    impl acacia_ecs::Component for ClashComponent {
        fn name() -> &'static str {
            "ClashComponent"
        }
    }
}

#[test]
#[should_panic(expected = "rebuild it against the running engine")]
fn a_component_layout_drift_panics_at_first_resolution() {
    let mut world = World::new();
    world.register_component::<host_side::ClashComponent>("ClashComponent");
    let entity = world.spawn();
    world.add_component(entity, host_side::ClashComponent::default());

    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&world),
        &seams,
    );
    let _ = ctx.get::<plugin_side::ClashComponent>();
}

#[test]
#[should_panic(expected = "rebuild it against the running engine")]
fn a_resource_layout_drift_panics_at_first_resolution() {
    let mut world = World::new();
    world.insert_resource(host_side::Clash::default());
    let entity = world.spawn();

    let mut resources = ResourceAccessRegistry::new();
    resources.register::<host_side::Clash>();
    let seams = ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()));
    let ctx = ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&world),
        &seams,
    );
    let _ = ctx.resource::<plugin_side::Clash>();
}

#[test]
#[should_panic(expected = "rebuild it against the running engine")]
fn an_event_layout_drift_panics_at_first_resolution() {
    let mut world = World::new();
    let entity = world.spawn();

    let mut events = EventAccessRegistry::new();
    events.register::<host_side::ClashEvent>();
    let seams = ScriptSeams::new(Arc::new(ResourceAccessRegistry::new()), Arc::new(events));
    let ctx = ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&world),
        &seams,
    );
    let _ = ctx.events::<plugin_side::ClashEvent>();
}

/// The matched-layout side of the handshake: the same name resolving with the
/// registered layout goes straight through on every axis.
#[test]
fn matching_layouts_resolve_without_tripping_the_handshake() {
    let mut world = World::new();
    world.register_component::<host_side::ClashComponent>("ClashComponent");
    world.insert_resource(host_side::Clash { value: 3, _pad: 4 });
    let entity = world.spawn();
    world.add_component(entity, host_side::ClashComponent([1, 2]));

    let mut resources = ResourceAccessRegistry::new();
    resources.register::<host_side::Clash>();
    let mut events = EventAccessRegistry::new();
    events.register::<host_side::ClashEvent>();
    let seams = ScriptSeams::new(Arc::new(resources), Arc::new(events));
    let ctx = ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&world),
        &seams,
    );

    assert_eq!(ctx.get::<host_side::ClashComponent>().unwrap().0, [1, 2]);
    assert_eq!(ctx.resource::<host_side::Clash>().unwrap().value, 3);
    assert!(ctx.events::<host_side::ClashEvent>().is_empty());
}
