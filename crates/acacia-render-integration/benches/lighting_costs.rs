//! What many point and spot lights, their shadow maps, probe volumes,
//! reflection probes and the light of the sky cost the GPU at 1920x1080, each
//! in the same room.

use std::ops::RangeInclusive;
use std::path::Path;
use std::time::Duration;

use acacia_app::App;
use acacia_benchmark_support::criterion_parameterized_cases;
use acacia_core::{Asset, AssetId, Vector3};
use acacia_gpu::GpuDevice;
use acacia_light3d::{
    PointLight3D, ProbeVolume, ProbeVolumeData, ProbeVolumeSample, ReflectionProbe, ReflectionProbeMode,
    ReflectionProbeUpdate, ShadowState, SpotLight3D,
};
use acacia_loader::AssetServer;
use acacia_loader::catalog::{Catalog, CatalogEntry, GroupDescriptor, GroupId};
use acacia_material::light_buffer::LightBuffer3D;
use acacia_node::NodeInstanceSource;
use criterion::{Criterion, SamplingMode, criterion_group};
use glam::{Quat, Vec2, Vec3};

mod frame_device;
mod frame_room;
#[path = "../../acacia-shader-test-support/src/fixtures/lighting.rs"]
mod lighting;
#[allow(dead_code, reason = "the scenes serve several benchmarks, and each draws its own")]
mod render_pass_scenes;
#[path = "../../acacia-shader-test-support/src/fixtures/uniform_sky.rs"]
mod uniform_sky;

use frame_room::Picture;
use render_pass_scenes as scenes;

/// What lights the room.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lights {
    None,
    /// One point light in three, the others spot lights.
    Punctual {
        count: u32,
        shadows: bool,
    },
    ProbeVolumes(u32),
    /// The lights of `PUNCTUAL`, and probes that captured the room once or,
    /// with `every_frame`, capture all of it again in each frame.
    ReflectionProbes {
        count: u32,
        every_frame: bool,
    },
    Sky,
}

/// As many lights as have a shadow map: 8 point and 16 spot lights.
const PUNCTUAL: Lights = Lights::Punctual {
    count: 24,
    shadows: false,
};
const SHADOWED: Lights = Lights::Punctual {
    count: 24,
    shadows: true,
};

/// Which passes of the frame a case times.
#[derive(Clone, Copy, Debug)]
enum Timed {
    /// The light clusters and the lighting of the deferred path.
    Lighting,
    /// The shadow maps of the point and spot lights, and the culling of what
    /// they draw.
    ShadowMaps,
    Frame,
}

impl Timed {
    fn selects(self, pass: &str) -> bool {
        match self {
            Self::Lighting => matches!(pass, "light_clusters" | "deferred_lighting"),
            Self::ShadowMaps => is_shadow_map(pass),
            Self::Frame => true,
        }
    }
}

fn is_shadow_map(pass: &str) -> bool {
    ["shadow_point_cube", "shadow_spot_", "cull_shadow_"]
        .iter()
        .any(|prefix| pass.starts_with(prefix))
}

impl Lights {
    /// The same room without what this adds to it.
    fn reference(self) -> Self {
        match self {
            Self::ReflectionProbes { .. } | SHADOWED => PUNCTUAL,
            _ => Self::None,
        }
    }

    /// The share of the picture this changes against its reference, and the
    /// light it adds, in steps of 255.
    fn change(self) -> (RangeInclusive<f64>, RangeInclusive<f64>) {
        match self {
            Self::None => (0.0..=0.0, 0.0..=0.0),
            SHADOWED => (0.01..=0.4, -20.0..=-0.3),
            Self::Punctual { .. } => (0.3..=1.0, 10.0..=150.0),
            Self::ReflectionProbes { .. } => (0.05..=0.6, 2.0..=80.0),
            Self::ProbeVolumes(_) | Self::Sky => (0.6..=1.0, 40.0..=220.0),
        }
    }

    fn light(self, app: &mut App, gpu: &GpuDevice) {
        match self {
            Self::None => {}
            Self::Punctual { count, shadows } => spawn_punctual(app, count, shadows),
            Self::ProbeVolumes(count) => spawn_probe_volumes(app, count),
            Self::ReflectionProbes { count, every_frame } => {
                PUNCTUAL.light(app, gpu);
                spawn_reflection_probes(app, count, every_frame);
            }
            Self::Sky => {
                app.add_resource(uniform_sky::uniform_sky(gpu, 0.4));
            }
        }
    }

    /// Assert that the frame's resources hold the lights.
    fn assert_prepared(self, app: &App, picture: &Picture) {
        let (count, shadowed) = match self {
            Self::Punctual { count, shadows } => (count, if shadows { count } else { 0 }),
            Self::ReflectionProbes { .. } => (24, 0),
            _ => (0, 0),
        };
        assert_eq!(app.world.resource::<LightBuffer3D>().count, count, "{self:?}");
        if self == Self::None {
            // The lighting pass covers the view's red clear color.
            assert!(picture.light() < 1.0, "a room without a light is black");
        }
        assert_eq!(
            app.world.resource::<ShadowState>().light_slots.len(),
            shadowed as usize,
            "{self:?}"
        );
        assert_eq!(picture.has_pass(is_shadow_map), shadowed > 0, "{self:?}");
        assert_eq!(
            picture.has_pass(|pass| pass == "reflection_capture_prefilter"),
            matches!(self, Self::ReflectionProbes { every_frame: true, .. }),
            "{self:?}"
        );
    }
}

/// The part of the wall the camera sees, in metres.
const VIEW: Vec2 = Vec2::new(24.0, 12.0);

/// The centre of cell `index` of `across` by `down` cells over the view, from
/// the wall's face.
fn cell(index: u32, across: u32, down: u32) -> Vec2 {
    let at = Vec2::new((index % across) as f32 + 0.5, (index / across) as f32 + 0.5);
    (at / Vec2::new(across as f32, down as f32) - 0.5) * VIEW
}

/// `count` lamps between the boxes, as bright together whatever their number.
/// Each reaches 4 metres: 256 of them then leave fewer lights to a cluster
/// than its list holds.
fn spawn_punctual(app: &mut App, count: u32, shadows: bool) {
    let across = if count == 256 { 32 } else { 8 };
    let share = 24.0 / count as f32;
    for index in 0..count {
        let position = scenes::FACE + cell(index, across, count / across).extend(3.0);
        let entity = app.world.spawn();
        if index % 3 == 0 {
            app.world.add_component(
                entity,
                PointLight3D::default()
                    .with_intensity(120.0 * share)
                    .and_then(|light| light.with_range(4.0))
                    .expect("a valid point light")
                    .with_casts_shadows(shadows),
            );
        } else {
            app.world.add_component(
                entity,
                SpotLight3D::default()
                    .with_intensity(15.0 * share)
                    .and_then(|light| light.with_range(4.0))
                    .expect("a valid spot light")
                    .with_casts_shadows(shadows),
            );
        }
        // A spot light shines along its +Z, here at the wall.
        app.world.add_component(
            entity,
            acacia_ecs::engine::world_transform_3d(position, Quat::from_rotation_y(std::f32::consts::PI), Vec3::ONE),
        );
    }
}

/// The catalog of the room's baked probes, which finds each by its key.
struct BakedProbes {
    group: GroupDescriptor,
    entries: Vec<CatalogEntry>,
}

impl Catalog for BakedProbes {
    fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
        self.entries.iter().find(|entry| entry.asset_id == id)
    }

    fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
        self.entries.iter().find(|entry| entry.keys[0] == key)
    }

    fn resolve_label(&self, _: &str) -> Vec<&CatalogEntry> {
        Vec::new()
    }

    fn group_descriptor(&self, id: GroupId) -> Option<&GroupDescriptor> {
        (id == self.group.id).then_some(&self.group)
    }

    fn all_entries(&self) -> &[CatalogEntry] {
        &self.entries
    }
}

/// `count` volumes side by side over the view, with a probe each metre. Each
/// reaches into the next as far as both fade out.
fn spawn_probe_volumes(app: &mut App, count: u32) {
    const SCENE: &str = "project://assets/room.acacianode";
    let across = count.div_ceil(2);
    let size = (VIEW / Vec2::new(across as f32, (count / across) as f32) + 2.0).extend(14.0);
    let mut volume = ProbeVolume::default();
    acacia_light3d::engine::set_probe_volume_size(&mut volume, size).expect("a valid probe volume");
    let probes = volume.probe_counts().iter().product::<u32>();
    let samples: Vec<_> = (0..probes)
        .map(|probe| ProbeVolumeSample {
            l0: Vec3::new(0.2, 0.3, 0.4) + (probe % 7) as f32 * 0.02,
            l1: [Vec3::splat(0.02), Vec3::splat(0.05), Vec3::splat(-0.05)],
            validity: 1.0,
            sky_visibility: [0.0; 4],
        })
        .collect();
    let data = acacia_light3d::engine::probe_volume_data_from_samples(volume.probe_counts(), &samples)
        .expect("a sample for each probe");
    let bytes = acacia_binary::typed_payload::encode(ProbeVolumeData::TYPE_NAME, &data).expect("the probes encode");

    let mut catalog = BakedProbes {
        group: GroupDescriptor {
            id: GroupId(1),
            file: "room-lighting.bin".into(),
            compression: acacia_core::PackCompression::None,
            always_loaded: false,
        },
        entries: Vec::new(),
    };
    NodeInstanceSource::register(&mut app.world);
    for index in 0..count {
        let source_node = format!("aaeb805e-e015-423f-a99c-{index:012x}")
            .parse()
            .expect("a node id");
        let position = scenes::FACE + cell(index, across, count / across).extend(5.0);
        let entity = app.world.spawn();
        app.world.add_component(entity, volume.clone());
        app.world.add_component(
            entity,
            acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::ONE),
        );
        app.world.add_component(
            entity,
            NodeInstanceSource {
                asset_id: None,
                source_path: SCENE.into(),
                source_node,
                instance_root: entity,
            },
        );
        catalog.entries.push(CatalogEntry {
            asset_id: AssetId::new(),
            type_name: ProbeVolumeData::TYPE_NAME.into(),
            content_group: catalog.group.id,
            offset: 0,
            compressed_size: bytes.len() as u32,
            uncompressed_size: bytes.len() as u32,
            dependencies: Vec::new(),
            keys: vec![
                ProbeVolumeData::baked_path(Path::new(SCENE), source_node)
                    .to_string_lossy()
                    .into_owned(),
            ],
            labels: Vec::new(),
        });
    }
    let ids: Vec<_> = catalog.entries.iter().map(|entry| entry.asset_id).collect();
    let mut server = app.world.resource_mut::<AssetServer>();
    server.add_catalog(catalog);
    for id in ids {
        assert!(
            server.load_from_bytes::<ProbeVolumeData>(id, &bytes).get().is_some(),
            "the baked probes load"
        );
    }
}

fn spawn_reflection_probes(app: &mut App, count: u32, every_frame: bool) {
    let across = count.min(8);
    let update = if every_frame {
        ReflectionProbeUpdate::EveryFrame
    } else {
        ReflectionProbeUpdate::OnLoad
    };
    for index in 0..count {
        let position = scenes::FACE + cell(index, across, count / across).extend(4.0);
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            ReflectionProbe::default()
                .with_mode(ReflectionProbeMode::Realtime)
                .with_update(update)
                .with_time_sliced(false)
                .with_size(Vector3::splat(12.0))
                .expect("a valid reflection probe"),
        );
        app.world.add_component(
            entity,
            acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::ONE),
        );
    }
}

/// The room under `lights`, drawn until nothing in it changes.
struct LitFrame {
    lights: Lights,
    app: App,
    picture: Picture,
}

impl LitFrame {
    fn new(gpu: &GpuDevice, lights: Lights) -> Self {
        let (mut app, _) = frame_room::room(gpu);
        lights.light(&mut app, gpu);
        let picture = frame_room::warm_up(&mut app, gpu, |_| {});
        lights.assert_prepared(&app, &picture);
        Self { lights, app, picture }
    }

    /// Assert that the picture shows the lights, against the same room
    /// without them.
    fn assert_shown(&self, gpu: &GpuDevice) {
        let reference = self.lights.reference();
        if reference != self.lights {
            let (share, light) = self.lights.change();
            self.picture.assert_changed(
                &Self::new(gpu, reference).picture,
                &format!("{:?}", self.lights),
                share,
                light,
            );
        }
    }
}

fn benchmark_suite(c: &mut Criterion) {
    let gpu = frame_device::gpu_or_exit();
    frame_device::record_adapter(&gpu);
    let mut group = c.benchmark_group("light3d");
    // Criterion plans its frames from their GPU time, which is less than they
    // take of the wall clock.
    group.sampling_mode(SamplingMode::Flat);
    group.sample_size(10);
    group.warm_up_time(Duration::from_millis(50));
    group.measurement_time(Duration::from_millis(50));

    let many = Lights::Punctual {
        count: 256,
        shadows: false,
    };
    let captured = |count| Lights::ReflectionProbes {
        count,
        every_frame: false,
    };
    let capturing = Lights::ReflectionProbes {
        count: 1,
        every_frame: true,
    };
    // Criterion calls a case several times: the frame it draws is made once.
    let mut frame: Option<LitFrame> = None;
    criterion_parameterized_cases!(
        group,
        [
            ("light3d.none.lighting", (Lights::None, Timed::Lighting)),
            ("light3d.point-spot.24.lighting", (PUNCTUAL, Timed::Lighting)),
            ("light3d.point-spot.256.lighting", (many, Timed::Lighting)),
            ("light3d.point-spot-shadowed.24.lighting", (SHADOWED, Timed::Lighting)),
            ("light3d.point-spot-shadowed.24.maps", (SHADOWED, Timed::ShadowMaps)),
            (
                "light3d.probe-volumes.1.lighting",
                (Lights::ProbeVolumes(1), Timed::Lighting)
            ),
            (
                "light3d.probe-volumes.8.lighting",
                (Lights::ProbeVolumes(8), Timed::Lighting)
            ),
            ("light3d.reflection-probes.8.lighting", (captured(8), Timed::Lighting)),
            ("light3d.reflection-probes.32.lighting", (captured(32), Timed::Lighting)),
            (
                "light3d.reflection-probes-every-frame.1.frame",
                (capturing, Timed::Frame)
            ),
            ("light3d.sky.lighting", (Lights::Sky, Timed::Lighting)),
        ],
        |b, &(lights, timed)| {
            if frame.as_ref().is_none_or(|frame| frame.lights != lights) {
                let made = LitFrame::new(&gpu, lights);
                made.assert_shown(&gpu);
                frame = Some(made);
            }
            let app = &mut frame.as_mut().expect("the case made its frame").app;
            frame_room::time_frames(
                b,
                app,
                &gpu,
                |_| {},
                |passes| scenes::pass_time(passes, |pass| timed.selects(pass)),
            );
        },
    );
    group.finish();
    drop(frame);

    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

criterion_group!(benches, benchmark_suite);
fn main() {
    frame_device::run(benches);
}
