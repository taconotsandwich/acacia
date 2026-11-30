use std::sync::Arc;

use acacia_app::App;
use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::GpuDevice;
use acacia_image::{ImageFormat, Texture};
use acacia_light3d::AtmosphereLight;
use acacia_material::{
    DiffusionProfile, MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_SHEEN, MaterialPipelineKind,
    MaterialStore, PbrMaterial, ShadingModel, SubsurfaceFeature,
};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::{RenderPipeline, RenderingPath};
use acacia_render3d::{MaterialId, MeshFilter3D, MeshRenderer3D};
use acacia_shader::ShaderLibrary;
use glam::{Quat, Vec3};

use super::probe::{Probe, SIZE};
use super::{Frame, Ordinary, Row};
use acacia_shader_test_support::loaded;

fn ordinary(kind: Ordinary) -> PbrMaterial {
    let mut material = PbrMaterial {
        base_color: [0.5, 0.35, 0.2, 1.0],
        metallic: 0.0,
        roughness: 0.45,
        ..Default::default()
    };
    match kind {
        Ordinary::Hair => {
            material.shading_model = ShadingModel::Hair;
            material.hair_shift = 0.25;
            material.hair_scatter = 0.25;
        }
        Ordinary::Coat => {
            material.clearcoat = 1.0;
            material.clearcoat_roughness = 0.25;
            material.lobe_flags = MATERIAL_FLAG_CLEARCOAT;
        }
        Ordinary::Sheen => {
            material.sheen_color = [0.4, 0.2, 0.1];
            material.sheen_roughness = 0.5;
            material.lobe_flags = MATERIAL_FLAG_SHEEN;
        }
    }
    material
}

fn spawn(app: &mut App, material: MaterialId, position: Vec3, scale: Vec3, angle: f32) {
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
            material,
            ..Default::default()
        },
    );
    app.world.add_component(
        entity,
        GlobalTransform3D {
            position,
            scale,
            rotation: Quat::from_rotation_z(angle),
        },
    );
}

fn setup(app: &mut App, row: Row, state: u32) {
    let cubes: Vec<_> = app
        .world
        .entities()
        .filter(|&entity| app.world.get_component::<MeshRenderer3D>(entity).is_some())
        .collect();
    assert_eq!(cubes.len(), 1, "reuse SurfaceScene's one cube bootstrap");
    assert!(app.world.despawn(cubes[0]));
    let ordinary_id = MaterialId(AssetId::new());
    let linked_id = MaterialId(AssetId::new());
    let profile = loaded(DiffusionProfile {
        scatter_distance: 0.000001,
        ..Default::default()
    });
    let mut linked = PbrMaterial {
        base_color: [0.5, 0.35, 0.2, 1.0],
        metallic: 0.0,
        roughness: 0.45,
        shading_model: if row.eye {
            ShadingModel::Eye
        } else {
            ShadingModel::Standard
        },
        diffusion_profile: (state != 0).then_some(profile),
        subsurface_mask: 0.5,
        subsurface_thickness: 1.0,
        ..Default::default()
    };
    if row.eye {
        // Eye reads the existing coat map as iris mask/depth. Without a
        // map its iris defaults to1, which is not eligible sclera.
        linked.clearcoat_texture = Some(loaded(Texture {
            width: 1,
            height: 1,
            format: ImageFormat::Rgba8,
            data: vec![0, 128, 255, 255],
            mips: Vec::new(),
        }));
        linked.iris_depth = 0.03;
    }
    app.world
        .resource_mut::<MaterialStore>()
        .insert(ordinary_id, ordinary(row.ordinary));
    app.world
        .resource_mut::<MaterialStore>()
        .insert(linked_id, linked);
    let (front, back) = if row.linked_near {
        (linked_id, ordinary_id)
    } else {
        (ordinary_id, linked_id)
    };
    spawn(
        app,
        front,
        Vec3::new(-0.2, -0.1, 3.5),
        Vec3::new(1.45, 1.7, 0.2),
        0.23,
    );
    if row.linked_near {
        // An explicit ordinary-nearest edge inside the linked foreground:
        // do not depend on the background ending at a fractional pixel.
        spawn(
            app,
            ordinary_id,
            Vec3::new(0.1, 0.1, 3.0),
            Vec3::new(0.5, 0.7, 0.2),
            -0.31,
        );
    }
    if row.clear {
        // Separate visible linked island activates SSS without covering the
        // ordinary surface's fractional boundary with another surface.
        spawn(
            app,
            linked_id,
            Vec3::new(1.2, 1.0, 4.0),
            Vec3::splat(0.5),
            -0.17,
        );
    } else {
        spawn(
            app,
            back,
            Vec3::new(0.0, 0.0, 4.5),
            Vec3::new(3.5, 3.5, 0.2),
            0.0,
        );
    }
    let pipeline = app.world.resource_mut::<RenderPipeline>();
    pipeline.shape_for(Some(RenderingPath::Deferred));
    if state == 2 {
        acacia_render::config::insert_feature_in_canonical_order(
            pipeline,
            Box::new(SubsurfaceFeature::new()),
        );
    }
}

pub(super) fn render(
    gpu: &GpuDevice,
    shaders: &Arc<ShaderLibrary>,
    probe: &Arc<Probe>,
    row: Row,
    state: u32,
) -> Frame {
    super::super::surface::SurfaceScene {
        samples: 4,
        scale: 1.0,
        forward: false,
        transmission: 0.0,
        kind: MaterialPipelineKind::Pbr,
        altitude: 0.0,
        role: AtmosphereLight::None,
        base_color: [0.5; 4],
    }
    .render_readback(
        gpu,
        shaders,
        false,
        |app| {
            setup(app, row, state);
            probe.install(app, gpu)
        },
        |app, rgb, capture| {
            assert_eq!(
                rgb.len(),
                (SIZE * SIZE * 4) as usize,
                "scene readback extent"
            );
            let (records, source) = capture.read(app, gpu);
            assert_eq!(
                source,
                if state == 2 { "sss_hdr" } else { "hdr" },
                "actual published scene path"
            );
            Frame::decode(rgb, records)
        },
    )
}
