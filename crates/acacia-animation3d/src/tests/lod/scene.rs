use super::*;
use acacia_app::{App, MinimalPlugins};
use acacia_ecs::{IntoSystem, System};
use acacia_loader::Handle;

/// An app with the animation runtime whose frame clock evaluates on demand.
pub(super) struct Scene {
    pub(super) app: App,
    evaluate: Box<dyn System>,
}

impl Scene {
    pub(super) fn new(server: AssetServer) -> Self {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_resource(server);
        app.add_plugin(crate::AnimationRuntimePlugin);
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(0.125);
        let mut evaluate: Box<dyn System> = Box::new(animation_evaluate::<false>.into_system());
        evaluate.initialize(&mut app.world);
        Self { app, evaluate }
    }

    pub(super) fn server(&mut self) -> acacia_ecs::MutRef<'_, AssetServer> {
        self.app.world.resource_mut::<AssetServer>()
    }

    /// An animator of `graph` at `lod` on the loaded skeleton asset `skeleton`.
    pub(super) fn spawn(&mut self, graph: &Handle<AnimationGraph3D>, skeleton: AssetId, lod: u8) -> Entity {
        let skeleton = self
            .app
            .world
            .resource::<AssetServer>()
            .get_handle::<Skeleton3D>(skeleton)
            .unwrap();
        let bones = skeleton.get().unwrap().bone_count;
        let mut animator = Animator3D::from_graph_handle(graph.clone());
        animator.lod_level = lod;
        let world = &mut self.app.world;
        let entity = world.spawn();
        world.insert(entity, animator);
        world.insert(entity, SkeletonRef { skeleton });
        world.insert(entity, PoseOutput::new(bones));
        world.insert(entity, SkinningData { matrices: Vec::new() });
        entity
    }

    pub(super) fn run(&mut self) {
        self.evaluate.run(&mut self.app.world);
    }

    /// The binding `entity` evaluated its latest frame with.
    pub(super) fn binding(&self, entity: Entity) -> SharedAnimationBinding {
        let cache = self.app.world.resource::<AnimationEvaluationCache>();
        cache.entries[&entity].binding.clone().unwrap()
    }

    pub(super) fn bones(&self, entity: Entity) -> Vec<u16> {
        self.binding(entity).as_ref().as_ref().unwrap().bones.clone()
    }

    /// The distinct bindings the evaluator holds.
    pub(super) fn bindings(&self) -> usize {
        let cache = self.app.world.resource::<AnimationEvaluationCache>();
        cache.bindings.entries.len()
    }
}

/// A loaded graph asset outside the server.
pub(super) fn loaded_graph(graph: AnimationGraph3D) -> Handle<AnimationGraph3D> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, graph));
    handle
}
