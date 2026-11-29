use acacia_app::App;
use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::GpuDevice;
use acacia_light3d::shadow::ShadowState;
use acacia_light3d::{AtmosphereLight, DirectionalLight3D};
use acacia_material::{MaterialPipelineKind, MaterialStore, PbrMaterial, ShadingModel};
use acacia_render3d::{MaterialId, MeshFilter3D, MeshRenderer3D};
use glam::Vec3;

use super::case::{self, Case, State};
use acacia_shader_test_support::loaded;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Linked,
    Profile0,
    Mask0,
    Metal,
    Hair,
    Iris,
    Sclera,
    MixedEye,
    Blocker,
}

pub(super) fn spawn(
    app: &mut App,
    material: PbrMaterial,
    position: Vec3,
    scale: Vec3,
    casts: bool,
) {
    let id = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(id, material);
    let e = app.world.spawn();
    app.world.add_component(
        e,
        MeshFilter3D {
            mesh: loaded(acacia_mesh::primitives::cube_mesh()),
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        e,
        MeshRenderer3D {
            material: id,
            casts_shadows: casts,
            ..Default::default()
        },
    );
    app.world.add_component(
        e,
        GlobalTransform3D {
            position,
            scale,
            ..Default::default()
        },
    );
}

fn configure(app: &mut App, kind: Kind, linked: bool, case: Case) {
    let ids: Vec<_> = app
        .world
        .resource::<MaterialStore>()
        .iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids.len(), 1);
    let store = app.world.resource_mut::<MaterialStore>();
    let material = store.get_mut::<PbrMaterial>(ids[0]).unwrap();
    if !linked || matches!(kind, Kind::Profile0 | Kind::Hair) {
        material.diffusion_profile = None;
    }
    match kind {
        Kind::Mask0 => material.subsurface_mask = 0.0,
        Kind::Metal => material.metallic = 1.0,
        Kind::Hair => {
            material.shading_model = ShadingModel::Hair;
            material.hair_scatter = 0.25;
        }
        Kind::Iris | Kind::Sclera | Kind::MixedEye => {
            material.shading_model = ShadingModel::Eye;
            material.clearcoat_texture = Some(case::texture([
                if kind == Kind::Iris {
                    255
                } else if kind == Kind::MixedEye {
                    128
                } else {
                    0
                },
                128,
                0,
                255,
            ]));
        }
        _ => {}
    }
    assert!(material.validate_subsurface().is_ok());
    // A real eligible cohort keeps the split active for ineligible main pixels.
    spawn(
        app,
        PbrMaterial {
            diffusion_profile: Some(loaded(case.profile)),
            metallic: 0.0,
            roughness: 1.0,
            ..Default::default()
        },
        Vec3::new(0.8, 0.8, 2.0),
        Vec3::splat(0.2),
        false,
    );
    if kind == Kind::Blocker {
        spawn(
            app,
            PbrMaterial::default(),
            Vec3::new(0.0, 0.0, 4.4),
            Vec3::new(1.0, 1.0, 0.1),
            true,
        );
    }
}

fn pixels(
    gpu: &GpuDevice,
    shaders: &std::sync::Arc<acacia_shader::ShaderLibrary>,
    state: State,
    kind: Kind,
    linked: bool,
    case: Case,
) -> Vec<u8> {
    super::super::super::surface::SurfaceScene {
        samples: 1,
        scale: case.scale,
        forward: false,
        transmission: 0.0,
        kind: MaterialPipelineKind::Pbr,
        altitude: 0.0,
        role: AtmosphereLight::None,
        base_color: case.base,
    }
    .render_readback(
        gpu,
        shaders,
        false,
        |app| {
            case::setup(app, state, case);
            configure(app, kind, linked, case);
        },
        |app, pixels, ()| {
            assert_eq!(pixels.len(), 32 * 32 * 4);
            if case.shadows {
                let e = app
                    .world
                    .entities()
                    .find(|&e| app.world.get_component::<DirectionalLight3D>(e).is_some())
                    .unwrap();
                let direction = app
                    .world
                    .get_component::<GlobalTransform3D>(e)
                    .unwrap()
                    .rotation
                    * Vec3::Z;
                let light_index = {
                    let lights = app.world.resource::<acacia_material::LightBuffer3D>();
                    let buffers = app.world.resource::<acacia_gpu::BufferStore>();
                    let buffer = buffers.get(lights.buffer).unwrap();
                    let record_size = std::mem::size_of::<acacia_material::GpuLight3D>();
                    let end = 16 + u64::from(lights.count) * record_size as u64;
                    let bytes = pollster::block_on(gpu.read_buffer(buffer, 16..end, None)).unwrap();
                    assert_eq!(bytes.len(), lights.count as usize * record_size);
                    let matching: Vec<_> = bytes
                        .as_chunks::<{ std::mem::size_of::<acacia_material::GpuLight3D>() }>()
                        .0
                        .iter()
                        .enumerate()
                        .filter_map(|(index, bytes)| {
                            let record: acacia_material::GpuLight3D =
                                bytemuck::pod_read_unaligned(bytes);
                            (record.direction_type[3] == 0.0
                                && record.direction_type[..3] == direction.to_array())
                            .then_some(index as u32)
                        })
                        .collect();
                    assert_eq!(
                        matching.len(),
                        1,
                        "the actual directional light is uploaded once"
                    );
                    matching[0]
                };
                let state = app.world.resource::<ShadowState>();
                assert!(
                    state.slots_of(e, light_index).is_some(),
                    "real shadow slot assigned to backside light"
                );
            }
            pixels
        },
    )
}

fn interior(pixels: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for y in 12..20 {
        for x in 12..20 {
            out.extend_from_slice(&pixels[(y * 32 + x) * 4..(y * 32 + x) * 4 + 3]);
        }
    }
    assert_eq!(out.len(), 64 * 3);
    out
}
fn energy(pixels: &[u8]) -> u32 {
    interior(pixels).into_iter().map(u32::from).sum()
}

pub(super) fn ordinary_and_forward(gpu: &GpuDevice) {
    let shaders = super::super::super::physical::library(gpu);
    let case = Case {
        forward: true,
        scale: 0.75,
        ..Default::default()
    };
    let front = pixels(gpu, &shaders, State::Front, Kind::Linked, true, case);
    let off = pixels(gpu, &shaders, State::Off, Kind::Linked, true, case);
    let back = pixels(gpu, &shaders, State::Back, Kind::Linked, true, case);
    assert!(
        energy(&front) > energy(&off) + 3000,
        "positive ordinary forward lighting"
    );
    assert!(
        energy(&back) > energy(&off) + 500,
        "positive thin forward term at render-scale .75"
    );
    let case = Case::default();
    for kind in [
        Kind::Profile0,
        Kind::Mask0,
        Kind::Metal,
        Kind::Hair,
        Kind::Iris,
    ] {
        let front = pixels(gpu, &shaders, State::Front, kind, false, case);
        assert!(
            energy(&front) > 64 * 3 * 5,
            "{kind:?} actual lit ordinary geometry"
        );
        let reference = pixels(gpu, &shaders, State::Back, kind, false, case);
        let linked = pixels(gpu, &shaders, State::Back, kind, true, case);
        assert_eq!(
            interior(&linked),
            interior(&reference),
            "{kind:?} remains exactly ordinary in an SSS output"
        );
        eprintln!("thin forward {kind:?}:3frames,64 exact ordinary RGB witnesses");
    }
    let iris = pixels(gpu, &shaders, State::Back, Kind::Iris, true, case);
    let sclera = pixels(gpu, &shaders, State::Back, Kind::Sclera, true, case);
    let mixed = pixels(gpu, &shaders, State::Back, Kind::MixedEye, true, case);
    assert!(energy(&sclera) > energy(&mixed) + 200);
    assert!(energy(&mixed) > energy(&iris) + 200);
    eprintln!(
        "thin forward21frames:positive raw path/scaled output,5 ordinary controls,Eye sclera/mixed/iris={}/{}/{}",
        energy(&sclera),
        energy(&mixed),
        energy(&iris)
    );
}

pub(super) fn shadows(gpu: &GpuDevice) {
    let shaders = super::super::super::physical::library(gpu);
    let case = Case {
        forward: true,
        shadows: true,
        ..Default::default()
    };
    let visible = pixels(gpu, &shaders, State::Back, Kind::Linked, true, case);
    let blocked = pixels(gpu, &shaders, State::Back, Kind::Blocker, true, case);
    let no_shadows = pixels(
        gpu,
        &shaders,
        State::Back,
        Kind::Blocker,
        true,
        Case {
            shadows: false,
            ..case
        },
    );
    assert!(
        energy(&visible) > energy(&blocked) + 1000,
        "actual backside shadow must occlude positive thin light"
    );
    assert_eq!(
        interior(&visible),
        interior(&no_shadows),
        "shadow-off retains the same visible receiver/light"
    );
    eprintln!("thin shadow3frames:actual shadow slots+occluder+shadow-off");
}
