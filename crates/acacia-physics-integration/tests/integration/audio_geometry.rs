use acacia_app::App;
use acacia_audio::engine::AudioState;
use acacia_audio::*;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{BodyType, Entity, Vector2, Vector3};
use acacia_ecs::{CollisionFilter, Transform2D, Transform3D, WorldTransform2D, WorldTransform3D};
use acacia_node::{NodeDimension, NodePlugin, create_node};
use acacia_physics2d::{Collider2D, ColliderShape2D, Rigidbody2D};
use acacia_physics2d_rapier::PhysicsPlugin2D;
use acacia_physics3d::{Collider3D, ColliderShape3D, Rigidbody3D};
use acacia_physics3d_rapier::PhysicsPlugin3D;
use glam::Vec3;

fn body(app: &mut App, dimension: AudioGeometryDimension, position: Vec3, layer: u8, trigger: bool) -> Entity {
    let filter = CollisionFilter::default().with_membership(1 << layer);
    let entity = create_node(
        &mut app.world,
        if dimension == AudioGeometryDimension::TwoD {
            NodeDimension::D2
        } else {
            NodeDimension::D3
        },
    );
    match dimension {
        AudioGeometryDimension::TwoD => {
            app.world
                .get_component_mut::<Transform2D>(entity)
                .unwrap()
                .set_local_position(position.truncate().to_script());
            let mut wt = app.world.get_component_mut::<WorldTransform2D>(entity).unwrap();
            *wt = acacia_ecs::engine::world_transform_2d(position.truncate(), wt.rotation(), wt.scale().to_glam());
            app.world
                .add_component(entity, Rigidbody2D::default().with_body_type(BodyType::Static));
            app.world.add_component(
                entity,
                Collider2D::default()
                    .with_shape(ColliderShape2D::circle(0.2))
                    .unwrap()
                    .with_is_trigger(trigger)
                    .with_filter(filter),
            );
        }
        AudioGeometryDimension::ThreeD => {
            app.world
                .get_component_mut::<Transform3D>(entity)
                .unwrap()
                .set_local_position(position.to_script());
            let mut wt = app.world.get_component_mut::<WorldTransform3D>(entity).unwrap();
            *wt = acacia_ecs::engine::world_transform_3d(position, wt.rotation().to_glam(), wt.scale().to_glam());
            app.world
                .add_component(entity, Rigidbody3D::default().with_body_type(BodyType::Static));
            app.world.add_component(
                entity,
                Collider3D::default()
                    .with_shape(ColliderShape3D::sphere(0.2))
                    .unwrap()
                    .with_is_trigger(trigger)
                    .with_filter(filter),
            );
        }
    }
    entity
}

struct Scene {
    app: App,
    dimension: AudioGeometryDimension,
    source: Entity,
    wall: Entity,
    voice: AudioVoiceId,
}

impl Scene {
    fn new(dimension: AudioGeometryDimension, trigger: bool) -> Self {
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
                AudioGeometryDimension::TwoD => {
                    app.world.add_component(
                        listener,
                        AudioListener2D {
                            index,
                            ..Default::default()
                        },
                    );
                }
                AudioGeometryDimension::ThreeD => {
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
        let selection = AudioListenerSelection {
            mask: 0x81,
            blend: AudioListenerBlend::Weighted,
        };
        let settings = AudioSourceSettings {
            listeners: selection,
            ..Default::default()
        };
        match dimension {
            AudioGeometryDimension::TwoD => {
                app.world.add_component(source, AudioSource2D::from(settings));
            }
            AudioGeometryDimension::ThreeD => {
                app.world.add_component(source, AudioSource3D::from(settings));
            }
        }
        app.update();
        let clip = AudioClip::buffered(vec![1.0; 32768].into(), 48_000, 1, 32768, 0.0);
        let voice = AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
            .play(
                &clip,
                &AudioPlayOptions {
                    placement: Some(match dimension {
                        AudioGeometryDimension::TwoD => AudioPlacement::Attached2D(source),
                        AudioGeometryDimension::ThreeD => AudioPlacement::Attached3D(source),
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
        AudioState::of_mut(&mut self.app.world.resource_mut::<Audio>())
            .set_geometry_occlusion(
                self.voice,
                Some(AudioGeometryOcclusion {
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
        let samples = AudioState::of(&self.app.world.resource::<Audio>())
            .render(1024)
            .unwrap();
        [samples[samples.len() - 2], samples[samples.len() - 1]]
    }
    fn state(&self) -> AudioGeometryOcclusionState {
        AudioState::of(&self.app.world.resource::<Audio>())
            .voice_geometry_occlusion(self.voice)
            .unwrap()
            .unwrap()
    }
}

#[test]
fn geometry_queries_isolate_listener_paths_and_ignore_source_and_listener_colliders() {
    for dimension in [AudioGeometryDimension::TwoD, AudioGeometryDimension::ThreeD] {
        let mut scene = Scene::new(dimension, false);
        let clear = scene.render();
        assert!(clear.iter().all(|sample| *sample > 0.1));
        scene.configure(u32::MAX, false);
        let blocked = scene.render();
        assert_eq!(scene.state().status, AudioGeometryOcclusionStatus::Ready);
        assert_eq!(scene.state().checked_listeners, 0x81);
        assert_eq!(scene.state().blocked_listeners, 1);
        let blocked_channel = if dimension == AudioGeometryDimension::TwoD {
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
    for dimension in [AudioGeometryDimension::TwoD, AudioGeometryDimension::ThreeD] {
        let mut scene = Scene::new(dimension, true);
        scene.configure(u32::MAX, false);
        scene.render();
        assert_eq!(scene.state().blocked_listeners, 0);
        scene.configure(u32::MAX, true);
        scene.render();
        assert_eq!(scene.state().blocked_listeners, 1);
        match dimension {
            AudioGeometryDimension::TwoD => {
                scene
                    .app
                    .world
                    .get_component_mut::<Transform2D>(scene.source)
                    .unwrap()
                    .set_local_position(Vector2::new(0.0, 4.0));
            }
            AudioGeometryDimension::ThreeD => {
                scene
                    .app
                    .world
                    .get_component_mut::<Transform3D>(scene.source)
                    .unwrap()
                    .set_local_position(Vector3::new(0.0, 4.0, 0.0));
            }
        }
        // NodePlugin publishes local transforms in PreRender; the following
        // audio spatial update observes that published world pose.
        scene.app.update();
        scene.render();
        assert_eq!(scene.state().blocked_listeners, 0);
        AudioState::of_mut(&mut scene.app.world.resource_mut::<Audio>())
            .set_geometry_occlusion(scene.voice, None)
            .unwrap();
        scene.render();
        assert_eq!(
            AudioState::of(&scene.app.world.resource::<Audio>())
                .voice_geometry_occlusion(scene.voice)
                .unwrap(),
            None
        );
    }
}
