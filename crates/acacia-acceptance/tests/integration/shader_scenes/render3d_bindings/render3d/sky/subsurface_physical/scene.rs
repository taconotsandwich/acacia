use std::sync::Arc;

use acacia_app::App;
use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::GpuDevice;
use acacia_image::{ImageFormat, Texture};
use acacia_light3d::AtmosphereLight;
use acacia_material::{
    DiffusionProfile, MaterialPipelineKind, MaterialStore, PbrMaterial, SubsurfaceFeature,
};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::{RenderPipeline, RenderingPath};
use acacia_render3d::{Camera3D, MaterialId, MeshFilter3D, MeshRenderer3D, Projection};
use acacia_shader::ShaderLibrary;
use glam::Vec3;

use super::probe::{Probe, SIZE};
use super::{Frame, Kind};
use acacia_shader_test_support::loaded;

fn texture(width: u32, height: u32, data: Vec<u8>) -> acacia_loader::Handle<Texture> {
    loaded(Texture {
        width,
        height,
        format: ImageFormat::Rgba8,
        data,
        mips: Vec::new(),
    })
}

fn spawn(app: &mut App, material: PbrMaterial, x: f32, z: f32, width: f32) {
    let id = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(id, material);
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        MeshFilter3D {
            mesh: loaded(cube_mesh()),
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        entity,
        MeshRenderer3D {
            material: id,
            ..Default::default()
        },
    );
    app.world.add_component(
        entity,
        GlobalTransform3D {
            position: Vec3::new(x, 0.0, z),
            scale: Vec3::new(width, 4.0, 2.0),
            ..Default::default()
        },
    );
}

fn setup(app: &mut App, distance: f32, kind: Kind) {
    let cameras: Vec<_> = app
        .world
        .entities()
        .filter(|&e| app.world.get_component::<Camera3D>(e).is_some())
        .collect();
    assert_eq!(cameras.len(), 1);
    app.world
        .get_component_mut::<Camera3D>(cameras[0])
        .unwrap()
        .projection = Projection::Orthographic {
        left: -1.0,
        right: 1.0,
        bottom: -1.0,
        top: 1.0,
        near: 0.1,
        far: 10.0,
    };
    let cubes: Vec<_> = app
        .world
        .entities()
        .filter(|&e| app.world.get_component::<MeshRenderer3D>(e).is_some())
        .collect();
    assert_eq!(cubes.len(), 1);
    assert!(app.world.despawn(cubes[0]));
    let profile = DiffusionProfile {
        scatter_color: Vec3::new(1.0, 0.4, 0.15),
        scatter_distance: distance,
        ..Default::default()
    };
    let linked = loaded(profile);
    let step: Vec<_> = (0..64)
        .flat_map(|x| {
            if x < 32 {
                [128, 128, 255, 255]
            } else {
                [218, 128, 218, 255]
            }
        })
        .collect();
    let normal = texture(64, 1, step);
    let base = PbrMaterial {
        base_color: [0.5, 0.5, 0.5, 1.0],
        metallic: 0.0,
        roughness: 1.0,
        diffusion_profile: Some(linked.clone()),
        subsurface_mask: 1.0,
        ..Default::default()
    };
    match kind {
        Kind::Step | Kind::Checker => {
            let mut material = base;
            material.normal_texture = Some(normal);
            if kind == Kind::Checker {
                let pixels = (0..64)
                    .flat_map(|i| {
                        let v = if (i % 8 + i / 8) % 2 == 0 { 64 } else { 192 };
                        [v, v, v, 255]
                    })
                    .collect();
                material.albedo_texture = Some(texture(8, 8, pixels));
            }
            spawn(app, material, 0.0, 4.0, 4.0);
        }
        Kind::Uniform => spawn(app, base, 0.0, 4.0, 4.0),
        Kind::ProfileEdge | Kind::DepthEdge | Kind::MaskEdge => {
            let mut left = base;
            left.normal_texture = Some(texture(1, 1, vec![128, 128, 255, 255]));
            let mut right = PbrMaterial {
                base_color: [0.5, 0.5, 0.5, 1.0],
                metallic: 0.0,
                roughness: 1.0,
                diffusion_profile: Some(if kind == Kind::ProfileEdge {
                    loaded(profile)
                } else {
                    linked
                }),
                subsurface_mask: if kind == Kind::MaskEdge { 0.0 } else { 1.0 },
                normal_texture: Some(texture(1, 1, vec![218, 128, 218, 255])),
                ..Default::default()
            };
            right.subsurface_thickness = 1.0;
            spawn(app, left, -0.5, 4.0, 1.0);
            spawn(
                app,
                right,
                0.5,
                if kind == Kind::DepthEdge { 4.6 } else { 4.0 },
                1.0,
            );
        }
    }
    let pipeline = app.world.resource_mut::<RenderPipeline>();
    pipeline.shape_for(Some(RenderingPath::Deferred));
    acacia_render::config::insert_feature_in_canonical_order(
        pipeline,
        Box::new(SubsurfaceFeature::new()),
    );
}

pub(super) fn render(
    gpu: &GpuDevice,
    shaders: &Arc<ShaderLibrary>,
    probe: &Arc<Probe>,
    samples: u32,
    distance: f32,
    kind: Kind,
) -> Frame {
    super::super::surface::SurfaceScene {
        samples,
        scale: 1.0,
        forward: false,
        transmission: 0.0,
        kind: MaterialPipelineKind::Pbr,
        altitude: 0.0,
        role: AtmosphereLight::None,
        base_color: [0.5, 0.5, 0.5, 1.0],
    }
    .render_readback(
        gpu,
        shaders,
        false,
        |app| {
            setup(app, distance, kind);
            probe.install(app, gpu, SIZE)
        },
        |app, pixels, capture| {
            assert_eq!(
                pixels.len(),
                (SIZE * SIZE * 4) as usize,
                "physical scene readback extent"
            );
            let frame = Frame::new(capture.read(app, gpu), SIZE);
            let table = app
                .world
                .resource::<acacia_material::DiffusionProfileTable>()
                .gpu_profiles();
            let slot = usize::from(frame.header(16, 16) >> 4);
            assert!(slot != 0);
            assert_eq!(
                &table[slot].scatter[..3],
                &[distance, distance * 0.4, distance * 0.15],
                "actual profile projection uses physical metres"
            );
            frame
        },
    )
}
