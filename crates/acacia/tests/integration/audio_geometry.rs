use acacia::app::App;
use acacia::audio::*;
use acacia::core::Entity;
use acacia::ecs::{GlobalTransform2D, GlobalTransform3D, LocalTransform2D, LocalTransform3D};
use acacia::mathematics::{Vec2, Vec3};
use acacia::node::{NodeDimension, NodePlugin, create_node};
use acacia::physics2d::{BodyType2D, Collider2D, ColliderProps2D, PhysicsPlugin2D, Rigidbody2D};
use acacia::physics3d::{BodyType3D, Collider3D, ColliderProps3D, PhysicsPlugin3D, Rigidbody3D};

fn body(
    app: &mut App,
    dimension: GeometryDimension,
    position: Vec3,
    layer: u8,
    trigger: bool,
) -> Entity {
    let entity = create_node(
        &mut app.world,
        if dimension == GeometryDimension::TwoD {
            NodeDimension::D2
        } else {
            NodeDimension::D3
        },
    );
    match dimension {
        GeometryDimension::TwoD => {
            app.world
                .get_component_mut::<LocalTransform2D>(entity)
                .unwrap()
                .position = position.truncate();
            app.world
                .get_component_mut::<GlobalTransform2D>(entity)
                .unwrap()
                .position = position.truncate();
            app.world.add_component(
                entity,
                Rigidbody2D {
                    body_type: BodyType2D::Static,
                    ..Default::default()
                },
            );
            app.world.add_component(entity, Collider2D::circle(0.2));
            app.world.add_component(
                entity,
                ColliderProps2D {
                    is_trigger: trigger,
                    filter: acacia::ecs::CollisionFilter {
                        membership: 1 << layer,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
        }
        GeometryDimension::ThreeD => {
            app.world
                .get_component_mut::<LocalTransform3D>(entity)
                .unwrap()
                .position = position;
            app.world
                .get_component_mut::<GlobalTransform3D>(entity)
                .unwrap()
                .position = position;
            app.world.add_component(
                entity,
                Rigidbody3D {
                    body_type: BodyType3D::Static,
                    ..Default::default()
                },
            );
            app.world.add_component(entity, Collider3D::sphere(0.2));
            app.world.add_component(
                entity,
                ColliderProps3D {
                    is_trigger: trigger,
                    filter: acacia::ecs::CollisionFilter {
                        membership: 1 << layer,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
        }
    }
    entity
}

struct Scene {
    app: App,
    dimension: GeometryDimension,
    source: Entity,
    wall: Entity,
    voice: VoiceId,
}

impl Scene {
    fn new(dimension: GeometryDimension, trigger: bool) -> Self {
        let mut app = App::new();
        app.add_plugin(NodePlugin);
        app.add_plugin(PhysicsPlugin2D);
        app.add_plugin(PhysicsPlugin3D);
        app.add_plugin(AudioPlugin::without_output());
        let source = body(&mut app, dimension, Vec3::ZERO, 0, false);
        let wall = body(&mut app, dimension, -Vec3::X, 3, trigger);
        for (index, x) in [(0, -2.0), (7, 2.0)] {
            let listener = body(&mut app, dimension, Vec3::X * x, 0, false);
            match dimension {
                GeometryDimension::TwoD => {
                    app.world.add_component(
                        listener,
                        AudioListener2D {
                            index,
                            ..Default::default()
                        },
                    );
                }
                GeometryDimension::ThreeD => {
                    app.world.add_component(
                        listener,
                        AudioListener3D {
                            index,
                            ..Default::default()
                        },
                    );
                }
            }
        }
        let selection = ListenerSelection {
            mask: 0x81,
            blend: ListenerBlend::Weighted,
        };
        let settings = AudioSourceSettings {
            listeners: selection,
            ..Default::default()
        };
        match dimension {
            GeometryDimension::TwoD => {
                app.world.add_component(source, AudioSource2D { settings });
            }
            GeometryDimension::ThreeD => {
                app.world.add_component(source, AudioSource3D { settings });
            }
        }
        app.update();
        let clip = AudioClip::buffered(vec![1.0; 32768].into(), 48_000, 1, 32768, 0.0);
        let voice = app
            .world
            .resource_mut::<AudioState>()
            .play(
                &clip,
                &PlayOptions {
                    placement: Some(match dimension {
                        GeometryDimension::TwoD => Placement::Attached2D(source),
                        GeometryDimension::ThreeD => Placement::Attached3D(source),
                    }),
                    listeners: selection,
                    ..Default::default()
                },
            )
            .unwrap();
        Self {
            app,
            dimension,
            source,
            wall,
            voice,
        }
    }
    fn configure(&mut self, layers: u32, triggers: bool) {
        self.app
            .world
            .resource_mut::<AudioState>()
            .set_geometry_occlusion(
                self.voice,
                Some(GeometryOcclusionOptions {
                    dimension: self.dimension,
                    layer_mask: layers,
                    include_triggers: triggers,
                    query_interval_seconds: 0.0,
                    ..Default::default()
                }),
            )
            .unwrap();
    }
    fn render(&mut self) -> [f32; 2] {
        self.app.update();
        let samples = self
            .app
            .world
            .resource::<AudioState>()
            .render(1024)
            .unwrap();
        [samples[samples.len() - 2], samples[samples.len() - 1]]
    }
    fn state(&self) -> GeometryOcclusionState {
        self.app
            .world
            .resource::<AudioState>()
            .voice_geometry_occlusion(self.voice)
            .unwrap()
            .unwrap()
    }
}

#[test]
fn geometry_queries_isolate_listener_paths_and_ignore_source_and_listener_colliders() {
    for dimension in [GeometryDimension::TwoD, GeometryDimension::ThreeD] {
        let mut scene = Scene::new(dimension, false);
        let clear = scene.render();
        assert!(clear.iter().all(|sample| *sample > 0.1));
        scene.configure(u32::MAX, false);
        let blocked = scene.render();
        assert_eq!(scene.state().status, GeometryOcclusionStatus::Ready);
        assert_eq!(scene.state().checked_listeners, 0x81);
        assert_eq!(scene.state().blocked_listeners, 1);
        let blocked_channel = if dimension == GeometryDimension::TwoD {
            1
        } else {
            0
        };
        assert!((blocked[blocked_channel] / clear[blocked_channel] - 0.35).abs() < 1e-4);
        assert!((blocked[1 - blocked_channel] - clear[1 - blocked_channel]).abs() < 1e-5);
        scene.configure(1, false);
        let layers = scene.render();
        assert_eq!(scene.state().blocked_listeners, 0);
        for (actual, expected) in layers.into_iter().zip(clear) {
            assert!((actual - expected).abs() < 1e-5);
        }
        scene.configure(1 << 3, false);
        scene.render();
        assert_eq!(scene.state().blocked_listeners, 1);
        scene.app.world.despawn(scene.wall);
        scene.render();
        assert_eq!(scene.state().blocked_listeners, 0);
    }
}

#[test]
fn geometry_queries_follow_attached_sources_and_respect_trigger_settings() {
    for dimension in [GeometryDimension::TwoD, GeometryDimension::ThreeD] {
        let mut scene = Scene::new(dimension, true);
        scene.configure(u32::MAX, false);
        scene.render();
        assert_eq!(scene.state().blocked_listeners, 0);
        scene.configure(u32::MAX, true);
        scene.render();
        assert_eq!(scene.state().blocked_listeners, 1);
        match dimension {
            GeometryDimension::TwoD => {
                scene
                    .app
                    .world
                    .get_component_mut::<LocalTransform2D>(scene.source)
                    .unwrap()
                    .position = Vec2::new(0.0, 4.0);
            }
            GeometryDimension::ThreeD => {
                scene
                    .app
                    .world
                    .get_component_mut::<LocalTransform3D>(scene.source)
                    .unwrap()
                    .position = Vec3::new(0.0, 4.0, 0.0);
            }
        }
        // NodePlugin publishes local transforms in PreRender; the following
        // audio spatial update observes that published world pose.
        scene.app.update();
        scene.render();
        assert_eq!(scene.state().blocked_listeners, 0);
        scene
            .app
            .world
            .resource_mut::<AudioState>()
            .set_geometry_occlusion(scene.voice, None)
            .unwrap();
        scene.render();
        assert_eq!(
            scene
                .app
                .world
                .resource::<AudioState>()
                .voice_geometry_occlusion(scene.voice)
                .unwrap(),
            None
        );
    }
}
