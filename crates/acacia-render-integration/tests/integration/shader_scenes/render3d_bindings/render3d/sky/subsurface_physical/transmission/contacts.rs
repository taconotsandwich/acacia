use acacia_core::engine::{ToGlam, ToScript};
use std::sync::{Arc, Mutex};

use acacia_core::MaterialPipelineKind;
use acacia_ecs::WorldTransform3D;
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_light3d::{AtmosphereLight, DirectionalLight3D};
use acacia_material::{
    AdvancedRenderingConfig, AdvancedRenderingPlugin, ContactShadowConfig, MaterialStore, PbrMaterial, ShadingModel,
};
use acacia_render::{AcaciaRenderFeature, AcaciaRenderer};
use acacia_render3d::{Camera3D, CameraLens, MeshRenderer, ProjectionType};
use acacia_rhi::TextureFormat;
use glam::{Mat4, Quat, Vec3};

use super::case::{self, Case, State};
use super::outputs::spawn;
use acacia_shader_test_support::loaded;

// Retain the actual producer image through a side-effect read; no replacement
// mask, diagnostic shader, or mask decoder is introduced.
struct Witness(Arc<Mutex<Option<[GpuTextureId; 3]>>>);
impl AcaciaRenderFeature for Witness {
    fn id(&self) -> &'static str {
        "test::thin_contact_witness"
    }
    fn name(&self) -> &str {
        "Thin contact producer witness"
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            let target = Arc::clone(&self.0);
            graph.add_compute_pass("thin_contact_witness", |b| {
                let ids = ["contact_shadow_mask", "depth_linear", "normal"].map(|name| b.read(name));
                b.set_side_effect();
                b.set_compute_execute(move |_, resources| {
                    *target.lock().unwrap() = Some(ids.map(|id| resources.allocations.texture_handle(id).unwrap()));
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for Witness {}

#[derive(Clone, Copy, Debug)]
enum Row {
    Clear,
    Tilted,
    Blocked,
    Disabled,
    Hair,
    HairDisabled,
    Sloped,
    FineClear,
    FineBlocked,
}
impl Row {
    fn enabled(self) -> bool {
        !matches!(self, Self::Disabled | Self::HairDisabled)
    }
    fn fine(self) -> bool {
        matches!(self, Self::FineClear | Self::FineBlocked)
    }
    fn incident(self) -> Vec3 {
        if self.fine() {
            Vec3::new(0.001, 0.0, 1.0).normalize()
        } else {
            Vec3::new(0.9, 0.0, 0.436).normalize()
        }
    }
    fn hair(self) -> bool {
        matches!(self, Self::Hair | Self::HairDisabled)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Region {
    left: usize,
    top: usize,
    width: usize,
}
impl Region {
    fn pixels(self) -> impl Iterator<Item = (usize, usize)> {
        (self.top..self.top + 4).flat_map(move |y| (self.left..self.left + self.width).map(move |x| (x, y)))
    }
}
fn project(view_proj: Mat4, point: Vec3) -> (usize, usize) {
    let p = view_proj.project_point3(point);
    let x = ((p.x * 0.5 + 0.5) * 32.0).floor();
    let y = ((0.5 - p.y * 0.5) * 32.0).floor();
    assert!((2.0..30.0).contains(&x) && (2.0..30.0).contains(&y));
    (x as usize, y as usize)
}
fn position(inverse: Mat4, x: usize, y: usize, depth: f32) -> Vec3 {
    inverse.project_point3(Vec3::new(
        (x as f32 + 0.5) / 16.0 - 1.0,
        1.0 - (y as f32 + 0.5) / 16.0,
        depth,
    ))
}
struct ResultRow {
    pixels: Vec<u8>,
    masks: Option<Vec<[u32; 2]>>,
    region: Region,
}
fn render(gpu: &GpuDevice, shaders: &Arc<acacia_shader::ShaderLibrary>, row: Row) -> ResultRow {
    let case = Case {
        forward: true,
        contacts: true,
        ..Default::default()
    };
    super::super::super::surface::SurfaceScene {
        samples: 1,
        scale: 1.0,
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
            case::setup(app, State::Back, case);
            let meshes: Vec<_> = app
                .world
                .entities()
                .filter(|&e| app.world.get_component::<MeshRenderer>(e).is_some())
                .collect();
            assert_eq!(meshes.len(), 1);
            let mut transform = app
                .world
                .get_component_mut::<WorldTransform3D>(meshes[0])
                .unwrap();
            let mut position = Vec3::new(-0.45, 0.0, 3.001);
            let mut rotation = transform.rotation();
            let mut scale = Vec3::new(0.6, 1.0, 0.002);
            if matches!(row, Row::Sloped) {
                rotation = Quat::from_rotation_y(25.0_f32.to_radians()).to_script();
            }
            if row.fine() {
                position = Vec3::new(-0.0005, 0.0, 3.001);
                scale = Vec3::new(0.0008, 0.020, 0.002);
            }
            if row.hair() {
                rotation = Quat::from_rotation_z(std::f32::consts::PI).to_script();
            }
            *transform = acacia_ecs::engine::world_transform_3d(position, rotation.to_glam(), scale);
            let receiver_inverse = Mat4::from_scale_rotation_translation(scale, rotation.to_glam(), position).inverse();
            let ids: Vec<_> = app
                .world
                .resource::<MaterialStore>()
                .iter()
                .map(|(id, _)| id)
                .collect();
            assert_eq!(ids.len(), 1);
            let mut material_store = app
                .world
                .resource_mut::<MaterialStore>();
            let material = material_store
                .get_mut::<PbrMaterial>(ids[0])
                .unwrap();
            if row.hair() {
                let mut sub = material.subsurface();
                sub.profile = None;
                material.set_subsurface(sub);
                material.set_shading_model(ShadingModel::Hair);
                let mut hair = material.hair();
                hair.scatter = 0.25;
                material.set_hair(hair);
            } else if matches!(row, Row::Tilted | Row::Blocked | Row::Disabled) {
                material.set_normal_texture(Some(case::texture([218, 128, 218, 255])));
            }
            assert!(acacia_material::engine::pbr_validate_subsurface(material).is_ok());
            // The mixed Hair output still schedules the same backside producer.
            spawn(
                app,
                PbrMaterial::default()
                    .with_subsurface(acacia_material::Subsurface {
                        profile: Some(loaded(case.profile)),
                        ..Default::default()
                    })
                    .with_metallic(0.0)
                    .with_roughness(1.0),
                Vec3::new(0.8, 0.8, 2.0),
                Vec3::splat(0.2),
                false,
            );
            if matches!(row, Row::FineBlocked) {
                spawn(app, PbrMaterial::default(), Vec3::new(0.0, 0.0, 4.005),
                    Vec3::new(0.04, 0.04, 0.01), false);
            } else if matches!(row, Row::Blocked | Row::Disabled | Row::Hair | Row::HairDisabled) {
                spawn(
                    app,
                    PbrMaterial::default(),
                    Vec3::new(0.25, 0.0, 3.35),
                    Vec3::new(0.2, 0.7, 0.15),
                    false,
                );
            }
            let lights: Vec<_> = app
                .world
                .entities()
                .filter(|&e| app.world.get_component::<DirectionalLight3D>(e).is_some())
                .collect();
            assert_eq!(lights.len(), 1);
            let incident = row.incident();
            let mut wt = app
                .world
                .get_component_mut::<WorldTransform3D>(lights[0])
                .unwrap();
            *wt = acacia_ecs::engine::world_transform_3d(
                wt.position().to_glam(),
                Quat::from_rotation_arc(Vec3::Z, -incident),
                wt.scale().to_glam(),
            );
            let cameras: Vec<_> = app.world.entities()
                .filter(|&e| app.world.get_component::<Camera3D>(e).is_some()).collect();
            assert_eq!(cameras.len(), 1);
            if row.fine() {
                let mut view = app.world.get_component_mut::<Camera3D>(cameras[0]).unwrap();
                view.set_projection_type(ProjectionType::Orthographic {
                    left: -0.016,
                    right: 0.016,
                    bottom: -0.016,
                    top: 0.016,
                });
                let lens = view.lens();
                view.set_lens(CameraLens {
                    near_clip: 0.1,
                    far_clip: 10.0,
                    ..lens
                });
            }
            let view_proj = {
                let camera = app.world.get_component::<Camera3D>(cameras[0]).unwrap();
                let transform = app.world.get_component::<WorldTransform3D>(cameras[0]).unwrap();
                (camera.view_matrix(&transform) * camera.projection_matrix()).to_glam()
            };
            let centre = if row.fine() { Vec3::new(-0.0005, 0.0, 3.0) }
                else { Vec3::new(-0.45, 0.0, 3.0) };
            let (x, y) = project(view_proj, centre);
            let region = Region { left: if row.fine() { x } else { x - 2 },
                top: y - 2, width: if row.fine() { 1 } else { 4 } };
            let blocker = if row.fine() { (15, 16) }
                else { project(view_proj, Vec3::new(0.25, 0.0, 3.275)) };
            let witness = Arc::new(Mutex::new(None));
            if row.enabled() {
                app.add_plugin(AdvancedRenderingPlugin::with_config(
                    AdvancedRenderingConfig {
                        contact_shadows: Some(ContactShadowConfig {
                            length: 1.4,
                            max_distance: 10.0,
                            steps: 64,
                            thickness: if row.fine() { 0.126 } else { 0.1 },
                            half_resolution: false,
                        }),
                        ..Default::default()
                    },
                ));
                app.world
                    .resource_mut::<AcaciaRenderer>()
                    .add_feature(Box::new(Witness(Arc::clone(&witness))));
            }
            (witness, region, view_proj.inverse(), blocker, receiver_inverse)
        },
        |app, pixels, (witness, region, inverse, blocker, receiver_inverse)| {
            assert_eq!(pixels.len(), 32 * 32 * 4);
            let masks = if row.enabled() {
                let [handle, depth_handle, normal_handle] = witness
                    .lock().unwrap().expect("real contact producer/read executes");
                let textures = app.world.resource::<TextureStore>();
                assert_eq!(textures.format(handle).unwrap(), TextureFormat::Rg32Uint);
                assert_eq!(textures.format(depth_handle).unwrap(), TextureFormat::R32Float);
                assert_eq!(textures.format(normal_handle).unwrap(), TextureFormat::Rgba16Uint);
                // Reuse the existing byte-wise4/8-byte transfers for actual inputs.
                let depth_bytes = pollster::block_on(acacia_gpu::read_texture_rgba8(
                    gpu, textures.texture(depth_handle).unwrap(), 32, 32));
                assert_eq!(depth_bytes.len(), 32 * 32 * 4);
                let depth: Vec<_> = depth_bytes.as_chunks::<4>().0.iter().map(|p| f32::from_le_bytes(*p)).collect();
                let normals = super::super::probe::read_normals(gpu, textures.texture(normal_handle).unwrap(), 32, 32);
                assert_eq!(normals.len(), 32 * 32);
                let mut min_z = f32::INFINITY;
                let mut max_z = f32::NEG_INFINITY;
                for (x, y) in region.pixels() {
                    let d = depth[y * 32 + x];
                    assert!(d.is_finite() && d > 0.0 && d < 1.0, "actual receiver depth");
                    let point = position(inverse, x, y, d);
                    let local = receiver_inverse.transform_point3(point);
                    if row.fine() || matches!(row, Row::Sloped) {
                        assert!((local.z + 0.5).abs() < 0.01 && local.x.abs() < 0.5 && local.y.abs() < 0.5,
                            "{row:?} actual receiver point{point:?}, local{local:?}");
                    }
                    min_z = min_z.min(point.z);
                    max_z = max_z.max(point.z);
                    if row.fine() {
                        assert!((point.x + 0.0005).abs() < 0.00005 && (point.z - 3.0).abs() < 0.003);
                    } else if !matches!(row, Row::Sloped) {
                        assert!((point.z - 3.0).abs() < 0.003 && (point.x + 0.45).abs() < 0.3 && point.y.abs() < 0.5);
                    }
                    let words = normals[y * 32 + x];
                    let n = Vec3::new(half::f16::from_bits(words[0]).to_f32(),
                        half::f16::from_bits(words[1]).to_f32(), half::f16::from_bits(words[2]).to_f32());
                    assert!((0.99..1.01).contains(&n.length()));
                    assert!(n.dot(row.incident()) < -0.3, "actual backside shading normal{n:?}");
                    if matches!(row, Row::Sloped) {
                        let expected = Quat::from_rotation_y(25.0_f32.to_radians()) * -Vec3::Z;
                        assert!(n.dot(expected) > 0.999, "actual sloped geometric normal{n:?}");
                    } else if row.hair() || matches!(row, Row::Clear) || row.fine() { assert!(n.z < -0.99); }
                    else { assert!(n.x < -0.5 && n.z < -0.5, "actual tilted normal{n:?}"); }
                }
                let blocker_depth = depth[blocker.1 * 32 + blocker.0];
                if matches!(row, Row::Sloped) {
                    assert!(max_z - min_z > 0.02, "real resolved sloped depth gradient");
                }
                if matches!(row, Row::Clear | Row::Tilted | Row::Sloped | Row::FineClear) {
                    assert_eq!(blocker_depth, 1.0, "clear ray domain has no blocker");
                } else if matches!(row, Row::FineBlocked) {
                    for x in [14, 15, 17, 18] {
                        let p = position(inverse, x, 16, depth[16 * 32 + x]);
                        assert!((p.z - 4.0).abs() < 0.003, "fine footprint has real one-metre step{p:?}");
                    }
                } else {
                    let point = position(inverse, blocker.0, blocker.1, blocker_depth);
                    assert!((point.z - 3.275).abs() < 0.005 && (point.x - 0.25).abs() < 0.1,
                        "actual visible occluder depth/position{point:?}");
                }
                eprintln!("thin contact {row:?} input setup:{} actual depth/normal witnesses,region={region:?},blocker_depth={blocker_depth},z_span={}", region.width * 4, max_z - min_z);
                eprintln!("thin contact {row:?} capture ready");
                // This existing helper returns raw u16 words, without float decoding.
                let raw = crate::hdr_readback::read_hdr(
                    gpu,
                    textures.texture(handle).unwrap(),
                    32,
                    32,
                );
                assert_eq!(raw.len(), 32 * 32);
                Some(
                    raw.into_iter()
                        .map(|p| {
                            [
                                u32::from(p[0]) | (u32::from(p[1]) << 16),
                                u32::from(p[2]) | (u32::from(p[3]) << 16),
                            ]
                        })
                        .collect(),
                )
            } else {
                assert!(witness.lock().unwrap().is_none());
                None
            };
            ResultRow { pixels, masks, region }
        },
    )
}

fn region(row: &ResultRow) -> Vec<[u8; 3]> {
    row.region
        .pixels()
        .map(|(x, y)| {
            let p = &row.pixels[(y * 32 + x) * 4..][..4];
            assert_eq!(p[3], 255, "covered receiver pixel");
            p[..3].try_into().unwrap()
        })
        .collect()
}
fn sum(pixels: &[[u8; 3]]) -> u32 {
    pixels.iter().flatten().map(|&v| u32::from(v)).sum()
}

pub(super) fn qualify(gpu: &GpuDevice) {
    let shaders = super::super::super::physical::library(gpu);
    let clear = render(gpu, &shaders, Row::Clear);
    let tilted = render(gpu, &shaders, Row::Tilted);
    let blocked = render(gpu, &shaders, Row::Blocked);
    let disabled = render(gpu, &shaders, Row::Disabled);
    let hair = render(gpu, &shaders, Row::Hair);
    let hair_disabled = render(gpu, &shaders, Row::HairDisabled);
    for row in [&tilted, &blocked, &disabled, &hair, &hair_disabled] {
        assert_eq!(row.region, clear.region);
    }
    let clear_energy = sum(&region(&clear));
    let tilted_energy = sum(&region(&tilted));
    let visible_energy = sum(&region(&disabled));
    let blocked_energy = sum(&region(&blocked));
    assert!(
        clear_energy > 16 * 3 * 5 && tilted_energy > 16 * 3 * 5,
        "clear and tilted-normal thin light must remain positive:{clear_energy}/{tilted_energy}"
    );
    assert!(visible_energy > 16 * 3 * 5, "contact-off thin control is lit");
    assert!(sum(&region(&hair)) > 16 * 3 * 5, "lit mixed Hair control");
    for (name, row) in [
        ("clear", &clear),
        ("tilted", &tilted),
        ("blocked", &blocked),
        ("Hair", &hair),
    ] {
        let mut back_hits = 0;
        for (x, y) in row.region.pixels() {
            let [front, back] = row.masks.as_ref().unwrap()[y * 32 + x];
            assert_eq!(front, 0, "{name}: ordinary front arithmetic remains unobstructed");
            assert!(back <= 1, "one actual contact-enabled light");
            back_hits += back;
        }
        if matches!(name, "clear" | "tilted") {
            assert_eq!(back_hits, 0, "{name}: no geometric receiver self-hit");
        } else {
            assert!(
                back_hits >= 8,
                "{name}: visible oblique blocker must set actual backside bits"
            );
        }
        eprintln!(
            "thin contact {name}:16 raw RG32 witnesses,back_hits={back_hits},RGBsum={}",
            sum(&region(row))
        );
    }
    assert!(
        visible_energy > blocked_energy + 300,
        "real backside bits reduce actual thin radiance"
    );
    assert_eq!(
        region(&hair),
        region(&hair_disabled),
        "backside channel never changes ordinary Hair RGB"
    );
    let sloped = render(gpu, &shaders, Row::Sloped);
    let fine_clear = render(gpu, &shaders, Row::FineClear);
    let fine_blocked = render(gpu, &shaders, Row::FineBlocked);
    assert!(sum(&region(&sloped)) > 16 * 3 * 5, "sloped clear receiver is lit");
    let fine_energy = sum(&region(&fine_clear));
    assert!(fine_energy > 4 * 3 * 5, "fine clear receiver is lit:{fine_energy}");
    assert_eq!(fine_clear.region, fine_blocked.region);
    for (name, row, expected) in [
        ("sloped", &sloped, 0),
        ("fine_clear", &fine_clear, 0),
        ("fine_blocked", &fine_blocked, 1),
    ] {
        let mut hits = 0;
        for (x, y) in row.region.pixels() {
            let [front, back] = row.masks.as_ref().unwrap()[y * 32 + x];
            assert_eq!(front, 0, "{name}: front channel unchanged");
            assert_eq!(back, expected, "{name}: projective receiver-plane control");
            hits += back;
        }
        eprintln!(
            "thin contact {name}:raw witnesses={},back_hits={hits},RGBsum={}",
            row.region.width * 4,
            sum(&region(row))
        );
    }
    assert!(
        sum(&region(&fine_blocked)) + 4 * 3 * 5 < fine_energy,
        "fine real blocker reduces transmitted radiance"
    );
    eprintln!(
        "thin real contact9frames:clear={clear_energy},tilted={tilted_energy},blocked={blocked_energy},off={visible_energy};ordinaryHair16exactRGB"
    );
}

#[test]
fn contact_receiver_projection_and_mapped_basis_face_the_backlight() {
    let camera = Camera3D::default()
        .with_projection_type(ProjectionType::Orthographic {
            left: -1.0,
            right: 1.0,
            bottom: -1.0,
            top: 1.0,
        })
        .with_lens(CameraLens {
            near_clip: 0.1,
            far_clip: 10.0,
            ..CameraLens::default()
        });
    let view_proj = (camera.view_matrix(&WorldTransform3D::default()) * camera.projection_matrix()).to_glam();
    let centre = project(view_proj, Vec3::new(-0.45, 0.0, 3.0));
    assert_eq!(centre, (23, 16));
    let region = Region {
        left: centre.0 - 2,
        top: centre.1 - 2,
        width: 4,
    };
    let depth = view_proj.project_point3(Vec3::new(-0.45, 0.0, 3.0)).z;
    for (x, y) in region.pixels() {
        let p = position(view_proj.inverse(), x, y, depth);
        assert!((-0.75..=-0.15).contains(&p.x) && p.y.abs() < 0.5 && (p.z - 3.0).abs() < 1e-5);
    }
    let old = position(view_proj.inverse(), 7, 16, depth);
    assert!(old.x > 0.0, "old region sampled the opposite side of the view");
    let mesh = acacia_mesh::primitives::cube_mesh();
    let n = Vec3::from_array(acacia_mesh::engine::normals(&mesh)[4]);
    let t = Vec3::from_array(acacia_mesh::engine::tangents(&mesh)[4][..3].try_into().unwrap());
    assert_eq!(n, -Vec3::Z);
    assert!((t + Vec3::X).length() < 1e-6);
    let b = n.cross(t) * acacia_mesh::engine::tangents(&mesh)[4][3];
    let mapped = |r: u8| {
        let local = Vec3::new(f32::from(r), 128.0, 218.0) / 255.0 * 2.0 - Vec3::ONE;
        (t * local.x + b * local.y + n * local.z).normalize()
    };
    let light = Vec3::new(0.9, 0.0, 0.436).normalize();
    assert!(mapped(218).x < -0.5 && mapped(218).dot(light) < -0.9);
    assert!(mapped(38).dot(light) > 0.0, "old map faced the front hemisphere");
}
