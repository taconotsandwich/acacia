use acacia_audio::engine::AudioBanksInternal as _;
use acacia_audio::engine::AudioClipInternal;
use acacia_core::engine::{ToGlam, ToScript};
use std::sync::Arc;

use acacia_app::App;
use acacia_audio::engine::AudioState;
use acacia_audio::*;
use acacia_core::{AssetId, BodyType, Entity};
use acacia_ecs::{CollisionFilter, PhysicsLayerMask, Transform2D, Transform3D, WorldTransform2D, WorldTransform3D};
use acacia_loader::{AssetError, AssetLoader, AssetLoaderPlugin, AssetServer, LoadContext};
use acacia_node::{NodeDimension, NodePlugin, create_node};
use acacia_physics2d::{Collider2D, ColliderShape2D, Rigidbody2D};
use acacia_physics2d_rapier::PhysicsPlugin2D;
use acacia_physics3d::{Collider3D, ColliderShape3D, Rigidbody3D};
use acacia_physics3d_rapier::PhysicsPlugin3D;
use glam::Vec3;

// Off every axis, so the listener hears no exact hard pan.
const LISTENER: Vec3 = Vec3::new(-4.0, 0.0, 1.0);
const SOURCE: Vec3 = Vec3::new(0.0, 2.0, 0.0);
const WALL_LAYER: u8 = 3;
const CLIP_FRAMES: usize = 32_768;
const DIMENSIONS: [AudioGeometryDimension; 2] = [AudioGeometryDimension::TwoD, AudioGeometryDimension::ThreeD];

/// A material's occlusion and obstruction, in percent.
const THIN: [u8; 2] = [20, 0];
const THICK: [u8; 2] = [90, 10];

fn params([occlusion, obstruction]: [u8; 2]) -> AudioOcclusion {
    AudioOcclusion::default()
        .with_occlusion(f32::from(occlusion) / 100.0)
        .with_obstruction(f32::from(obstruction) / 100.0)
}

/// Decodes the two percentages. The real `.acaciadata` loader is not this test's
/// concern: only that a material the server holds reaches the ray. Registered
/// first under the same extension, it stands in the real loader's place: a server
/// with two loaders for a type cannot pick one for bytes no catalog describes.
struct MaterialLoader;

impl AssetLoader for MaterialLoader {
    type Asset = AudioSurfaceMaterial;

    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        Ok(AudioSurfaceMaterialDefinition {
            name: "Material".into(),
            transmission: params([bytes[0], bytes[1]]),
            absorption: [0.0; 3],
        }
        .into())
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

fn body(app: &mut App, dimension: AudioGeometryDimension, position: Vec3, layer: u8) -> Entity {
    let filter = CollisionFilter::default().with_membership(1 << layer);
    match dimension {
        AudioGeometryDimension::TwoD => {
            let entity = create_node(&mut app.world, NodeDimension::D2);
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
                    .with_filter(filter),
            );
            entity
        }
        AudioGeometryDimension::ThreeD => {
            let entity = create_node(&mut app.world, NodeDimension::D3);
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
                    .with_filter(filter),
            );
            entity
        }
    }
}

struct Scene {
    app: App,
    dimension: AudioGeometryDimension,
    source: Entity,
}

struct Playing {
    scene: Scene,
    voice: AudioVoiceId,
}

impl Scene {
    /// A source and a listener, each with a collider of its own.
    fn new(dimension: AudioGeometryDimension) -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.world.resource_mut::<AssetServer>().register_loader(MaterialLoader);
        app.add_plugin(NodePlugin);
        app.add_plugin(PhysicsPlugin2D);
        app.add_plugin(PhysicsPlugin3D);
        app.add_plugin(AudioPlugin::without_output());
        let source = body(&mut app, dimension, SOURCE, 0);
        let listener = body(&mut app, dimension, LISTENER, 0);
        let settings = AudioSourceSettings {
            listeners: selection(),
            ..Default::default()
        };
        match dimension {
            AudioGeometryDimension::TwoD => {
                app.world.add_component(listener, AudioListener2D::default());
                app.world.add_component(source, AudioSource2D::from(settings));
            }
            AudioGeometryDimension::ThreeD => {
                app.world.add_component(listener, AudioListener3D::default());
                app.world.add_component(source, AudioSource3D::from(settings));
            }
        }
        Self { app, dimension, source }
    }

    /// A collider partway along the ray from the listener to the source.
    fn wall(&mut self, along: f32) -> Entity {
        let position = LISTENER.lerp(SOURCE, along);
        body(&mut self.app, self.dimension, position, WALL_LAYER)
    }

    /// A wall of a material the asset server holds.
    fn wall_of(&mut self, along: f32, material: [u8; 2]) -> Entity {
        let id = AssetId::new();
        self.app
            .world
            .resource::<AssetServer>()
            .load_from_bytes::<AudioSurfaceMaterial>(id, &material);
        self.wall_named(along, id.to_string())
    }

    fn wall_named(&mut self, along: f32, reference: String) -> Entity {
        let wall = self.wall(along);
        self.app.world.add_component(wall, AudioSurface { material: reference });
        wall
    }

    fn play(mut self, samples: Vec<f32>, surface_materials: bool) -> Playing {
        self.app.update();
        let clip = AudioClip::buffered(samples.into(), 48_000, 1, CLIP_FRAMES as u64, 0.0);
        let voice = AudioState::of_mut(&mut self.app.world.resource_mut::<Audio>())
            .play(
                &clip,
                &AudioPlayOptions::default()
                    .with_placement(match self.dimension {
                        AudioGeometryDimension::TwoD => AudioPlacement::Attached2D(self.source),
                        AudioGeometryDimension::ThreeD => AudioPlacement::Attached3D(self.source),
                    })
                    .with_listeners(selection()),
            )
            .unwrap();
        let mut playing = Playing { scene: self, voice };
        playing.configure(u32::MAX, surface_materials);
        playing
    }
}

impl Playing {
    fn configure(&mut self, layer_mask: u32, surface_materials: bool) {
        AudioState::of_mut(&mut self.scene.app.world.resource_mut::<Audio>())
            .set_geometry_occlusion(
                self.voice,
                Some(
                    AudioGeometryOcclusion::default()
                        .with_dimension(self.scene.dimension)
                        .with_layer_mask(PhysicsLayerMask::new(layer_mask))
                        .with_query_interval_seconds(0.0)
                        .with_surface_materials(surface_materials),
                ),
            )
            .unwrap();
    }

    /// Run an update and read back what the ray found for the listener.
    fn loss(&mut self) -> Option<AudioOcclusion> {
        self.scene.app.update();
        let audio_audio = self.scene.app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        let state = audio.voice_geometry_occlusion(self.voice).unwrap().unwrap();
        assert_eq!(state.status, AudioGeometryOcclusionStatus::Ready);
        let loss = audio.voice_listener_occlusion(self.voice, 0).unwrap();
        assert_eq!(state.blocked_listeners != 0, loss.is_some());
        loss
    }

    /// Run an update and measure the settled second half of a render.
    fn level(&mut self) -> f32 {
        self.scene.app.update();
        let samples = AudioState::of(&self.scene.app.world.resource::<Audio>())
            .render(4_096)
            .unwrap();
        let tail = &samples[samples.len() / 2..];
        let energy: f32 = tail.iter().map(|sample| sample * sample).sum();
        (energy / tail.len() as f32).sqrt()
    }
}

fn selection() -> AudioListenerSelection {
    AudioListenerSelection::default()
        .with_mask(1)
        .with_blend(AudioListenerBlend::Weighted)
}

fn dc() -> Vec<f32> {
    vec![1.0; CLIP_FRAMES]
}

/// The highest frequency a clip can hold, which a low-pass cuts hardest.
fn nyquist() -> Vec<f32> {
    (0..CLIP_FRAMES)
        .map(|frame| if frame % 2 == 0 { 1.0 } else { -1.0 })
        .collect()
}

fn close(actual: Option<AudioOcclusion>, expected: AudioOcclusion) {
    let actual = actual.expect("the ray should cost something");
    assert!(
        (actual.occlusion - expected.occlusion).abs() < 1e-6
            && (actual.obstruction - expected.obstruction).abs() < 1e-6,
        "{actual:?} != {expected:?}"
    );
}

#[test]
fn a_ray_accumulates_the_material_of_every_wall_it_crosses() {
    for dimension in DIMENSIONS {
        let mut scene = Scene::new(dimension);
        let first = scene.wall_of(0.25, THIN);
        let second = scene.wall_of(0.75, THICK);
        let mut playing = scene.play(dc(), true);
        close(
            playing.loss(),
            AudioOcclusion::default()
                .with_occlusion(1.0 - 0.8 * 0.1)
                .with_obstruction(0.1),
        );

        playing.configure(1, true);
        assert_eq!(playing.loss(), None, "the walls are on another layer");
        playing.configure(1 << WALL_LAYER, true);

        playing.scene.app.world.despawn(second);
        close(playing.loss(), params(THIN));
        playing.scene.app.world.despawn(first);
        assert_eq!(playing.loss(), None);
    }
}

#[test]
fn the_colliders_of_the_source_and_the_listener_do_not_count() {
    for dimension in DIMENSIONS {
        let mut playing = Scene::new(dimension).play(dc(), true);
        assert_eq!(playing.loss(), None);
    }
}

#[test]
fn two_materials_differ_in_filter() {
    for dimension in DIMENSIONS {
        let level = |samples: Vec<f32>, material: [u8; 2]| {
            let mut scene = Scene::new(dimension);
            scene.wall_of(0.5, material);
            let mut playing = scene.play(samples, true);
            close(playing.loss(), params(material));
            playing.level()
        };
        let thin = level(nyquist(), THIN) / level(dc(), THIN);
        let thick = level(nyquist(), THICK) / level(dc(), THICK);
        assert!(
            thick * 3.0 < thin,
            "the thick material should keep far less of the highs: {thick} against {thin}"
        );
        assert!(level(dc(), THICK) < level(dc(), THIN));
    }
}

#[test]
fn a_collider_without_a_usable_material_costs_blocked() {
    let blocked = AudioGeometryOcclusion::default().blocked;
    for dimension in DIMENSIONS {
        let mut scene = Scene::new(dimension);
        scene.wall(0.5);
        let mut playing = scene.play(dc(), true);
        close(playing.loss(), blocked);

        let mut scene = Scene::new(dimension);
        scene.wall_named(0.5, "no/such/material".to_string());
        let mut playing = scene.play(dc(), true);
        close(playing.loss(), blocked);
        close(playing.loss(), blocked);
        let audio_audio = playing.scene.app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        let issues = audio.room_issues();
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(
            issues[0].starts_with("surface material 'no/such/material':"),
            "{issues:?}"
        );
    }
}

#[test]
fn a_material_only_a_bank_holds_costs_the_ray_until_its_bank_unloads() {
    let blocked = AudioGeometryOcclusion::default().blocked;
    assert_ne!(blocked, params(THIN));
    for dimension in DIMENSIONS {
        let reference = AssetId::new();
        let mut scene = Scene::new(dimension);
        scene.wall_named(0.5, reference.to_string());
        let mut playing = scene.play(dc(), true);
        close(playing.loss(), blocked);
        close(playing.loss(), blocked);
        assert_eq!(
            AudioState::of(&playing.scene.app.world.resource::<Audio>()).room_issues(),
            [format!("surface material '{reference}': it could not be loaded")]
        );

        let mut scene = Scene::new(dimension);
        let banks = AudioState::of(&scene.app.world.resource::<Audio>()).banks().clone();
        let bank = banks.create("walls").unwrap();
        let material = Arc::new(AudioSurfaceMaterial::from(AudioSurfaceMaterialDefinition {
            name: "Material".into(),
            transmission: params(THIN),
            absorption: [0.0; 3],
        }));
        let version = Arc::downgrade(&material);
        banks
            .insert(bank, "wall", AudioBankAsset::SurfaceMaterial(reference, material))
            .unwrap();
        let wall = scene.wall_named(0.5, reference.to_string());
        let mut playing = scene.play(dc(), true);
        close(playing.loss(), params(THIN));
        close(playing.loss(), params(THIN));
        assert_eq!(
            AudioState::of(&playing.scene.app.world.resource::<Audio>()).room_issues(),
            [] as [String; 0]
        );

        // The wall leases the bank, so the unload waits and the ray still pays
        // the material.
        banks.unload(bank).unwrap();
        close(playing.loss(), params(THIN));
        assert!(banks.info(bank).unwrap().unloading);
        assert_eq!(
            AudioState::of(&playing.scene.app.world.resource::<Audio>()).room_issues(),
            [] as [String; 0]
        );

        // Once the wall names nothing, the unload finishes.
        playing.scene.app.world.remove_component::<AudioSurface>(wall);
        close(playing.loss(), blocked);
        assert!(banks.info(bank).is_err(), "the bank unloaded");
        assert!(version.upgrade().is_none(), "nothing retains the material");

        // Named again, the material is one no bank holds.
        playing.scene.app.world.add_component(
            wall,
            AudioSurface {
                material: reference.to_string(),
            },
        );
        close(playing.loss(), blocked);
        close(playing.loss(), blocked);
        assert_eq!(
            AudioState::of(&playing.scene.app.world.resource::<Audio>()).room_issues(),
            [format!("surface material '{reference}': it could not be loaded")]
        );
    }
}

#[test]
fn options_left_alone_apply_blocked_once_whatever_the_materials() {
    let blocked = AudioGeometryOcclusion::default().blocked;
    for dimension in DIMENSIONS {
        let mut scene = Scene::new(dimension);
        scene.wall_of(0.25, THIN);
        scene.wall_of(0.75, THICK);
        let mut playing = scene.play(dc(), false);
        assert_eq!(playing.loss(), Some(blocked));
    }
}
