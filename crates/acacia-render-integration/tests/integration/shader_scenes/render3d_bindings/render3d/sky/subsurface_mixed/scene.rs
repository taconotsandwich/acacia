use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_app::App;
use acacia_core::{AssetId, MaterialPipelineKind};
use acacia_gpu::GpuDevice;
use acacia_image::ImageFormat;
use acacia_light3d::AtmosphereLight;
use acacia_material::{
    AcaciaSubsurfaceFeature, Clearcoat, Eye, Hair, MaterialStore, PbrMaterial, ShadingModel, Sheen, Subsurface,
};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::{AcaciaRenderer, RenderingPath};
use acacia_render3d::{MaterialId, MeshRenderer};
use acacia_shader::ShaderLibrary;
use glam::{Quat, Vec3};

use super::probe::{Probe, SIZE};
use super::{Frame, Ordinary, Row};
use acacia_shader_test_support::loaded;

fn ordinary(kind: Ordinary) -> PbrMaterial {
    let mut material = PbrMaterial::default()
        .with_base_color(acacia_core::Color::new(0.5, 0.35, 0.2, 1.0))
        .with_metallic(0.0)
        .with_roughness(0.45);
    match kind {
        Ordinary::Hair => {
            material.set_shading_model(ShadingModel::Hair);
            material.set_hair(Hair {
                shift: 0.25,
                scatter: 0.25,
                ..Default::default()
            });
        }
        Ordinary::Coat => {
            material.set_clearcoat(Clearcoat {
                factor: 1.0,
                roughness: 0.25,
                ..Default::default()
            });
        }
        Ordinary::Sheen => {
            material.set_sheen(Sheen {
                color: [0.4, 0.2, 0.1],
                roughness: 0.5,
                ..Default::default()
            });
        }
    }
    material
}

fn spawn(app: &mut App, material: MaterialId, position: Vec3, scale: Vec3, angle: f32) {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    app.world
        .add_component(entity, MeshRenderer::default().with_material(material.into()));
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(Quat::from_rotation_z(angle).to_script())
            .with_local_scale(scale.to_script())
            .to_world(),
    );
}

fn setup(app: &mut App, row: Row, state: u32) {
    let cubes: Vec<_> = app
        .world
        .entities()
        .filter(|&entity| app.world.get_component::<MeshRenderer>(entity).is_some())
        .collect();
    assert_eq!(cubes.len(), 1, "reuse SurfaceScene's one cube bootstrap");
    assert!(app.world.despawn(cubes[0]));
    let ordinary_id = MaterialId(AssetId::new());
    let linked_id = MaterialId(AssetId::new());
    let profile = loaded(acacia_material::engine::diffusion_profile_from_data(
        acacia_material::engine::DiffusionProfileData {
            scatter_distance: 0.000001,
            ..Default::default()
        },
    ));
    let mut linked = PbrMaterial::default()
        .with_base_color(acacia_core::Color::new(0.5, 0.35, 0.2, 1.0))
        .with_metallic(0.0)
        .with_roughness(0.45)
        .with_shading_model(if row.eye {
            ShadingModel::Eye
        } else {
            ShadingModel::Standard
        })
        .with_subsurface(Subsurface {
            profile: (state != 0).then_some(profile),
            mask: 0.5,
            thickness: 1.0,
            ..Default::default()
        });
    if row.eye {
        // Eye reads the existing coat map as iris mask/depth. Without a
        // map its iris defaults to1, which is not eligible sclera.
        linked.set_clearcoat(Clearcoat {
            texture_asset: Some(loaded(acacia_image::engine::texture_new(
                1,
                1,
                ImageFormat::Rgba8,
                vec![0, 128, 255, 255],
                Vec::new(),
            ))),
            ..linked.clearcoat()
        });
        linked.set_eye(Eye {
            iris_depth: 0.03,
            ..linked.eye()
        });
    }
    app.world
        .resource_mut::<MaterialStore>()
        .insert(ordinary_id, ordinary(row.ordinary));
    app.world.resource_mut::<MaterialStore>().insert(linked_id, linked);
    let (front, back) = if row.linked_near {
        (linked_id, ordinary_id)
    } else {
        (ordinary_id, linked_id)
    };
    spawn(app, front, Vec3::new(-0.2, -0.1, 3.5), Vec3::new(1.45, 1.7, 0.2), 0.23);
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
        spawn(app, linked_id, Vec3::new(1.2, 1.0, 4.0), Vec3::splat(0.5), -0.17);
    } else {
        spawn(app, back, Vec3::new(0.0, 0.0, 4.5), Vec3::new(3.5, 3.5, 0.2), 0.0);
    }
    let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
    pipeline.shape_for(Some(RenderingPath::Deferred));
    if state == 2 {
        pipeline.add_feature(Box::new(AcaciaSubsurfaceFeature::new()));
    }
}

pub(super) fn render(gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>, probe: &Arc<Probe>, row: Row, state: u32) -> Frame {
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
            assert_eq!(rgb.len(), (SIZE * SIZE * 4) as usize, "scene readback extent");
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
