mod pose;

use super::{enabled, near};
use crate::lighting::direct::probe::Frame;
use crate::lighting::direct::scene::{Config, LitScene, shader_library};
use crate::lighting::indirect::reflection_assets::{ProbeAsset, packed_probes, solid};
use crate::render2d_frame::loaded;
use acacia_core::AssetId;
use acacia_ecs::{Entity, GlobalTransform3D};
use acacia_gpu::api::{
    BufferDescriptor, CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo,
};
use acacia_gpu::{
    BufferUsages, Extent3d, GpuDevice, Origin3d, TexelCopyBufferLayout, TextureAspect,
};
use acacia_material::{
    DeferredLightingPipelineRes, DiffusionProfile, MaterialStore, PbrMaterial, SubsurfaceFeature,
};
use acacia_mesh::primitives::cube_mesh;
use acacia_post::{SsrConfig, SsrTemporalState};
use acacia_render::{FrameTarget, RenderTargetSettings, RenderingPath, ViewHistoryStore};
use acacia_render3d::{MaterialId, MeshFilter3D, MeshRenderer3D};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use glam::{Quat, Vec3, Vec4};
use std::sync::Arc;

struct HitScene {
    scene: LitScene,
    source: Entity,
    material: MaterialId,
    fallback: Vec3,
    _probes: Vec<ProbeAsset>,
}

fn physical_center(frame: &Frame) -> Vec3 {
    assert!(frame.pre_exposure.is_finite() && frame.pre_exposure > 0.0);
    frame.pixel(frame.width / 2, frame.height / 2) / frame.pre_exposure
}

fn source_pixels(frame: &Frame, channel: usize) -> usize {
    assert!(frame.width > 0 && frame.height > 0);
    (0..frame.height)
        .flat_map(|y| (0..frame.width).map(move |x| (x, y)))
        .filter(|&(x, y)| frame.pixel(x, y)[channel] / frame.pre_exposure > 4.0)
        .count()
}

fn history_center(fixture: &mut HitScene, gpu: &GpuDevice, frame: &Frame) -> Vec4 {
    let textures: Vec<_> = fixture
        .scene
        .world_mut()
        .resource::<ViewHistoryStore>()
        .states()
        .filter_map(|(_, state)| state.get::<SsrTemporalState>())
        .filter_map(|state| state.history_texture())
        .collect();
    assert_eq!(
        textures.len(),
        1,
        "the actual rendered view owns one completed SSR history"
    );
    read_texture_center(gpu, &textures[0], frame.width, frame.height)
}

pub(super) fn read_texture_center(
    gpu: &GpuDevice,
    texture: &acacia_gpu::api::Texture,
    width: u32,
    height: u32,
) -> Vec4 {
    let size = texture.size();
    assert_eq!(
        [size.width, size.height, size.depth_or_array_layers],
        [width, height, 1]
    );
    let buffer = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("ssr_history_center_readback"),
            size: 8,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        })
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("ssr_history_center_readback"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d {
                x: width / 2,
                y: height / 2,
                z: 0,
            },
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &buffer,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: None,
                rows_per_image: None,
            },
        },
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let submission = gpu.submit(encoder.finish()).unwrap();
    let bytes = pollster::block_on(gpu.read_buffer(&buffer, 0..8, Some(submission))).unwrap();
    assert_eq!(bytes.len(), 8);
    Vec4::from_array(std::array::from_fn(|channel| {
        let at = channel * 2;
        half::f16::from_bits(u16::from_le_bytes([bytes[at], bytes[at + 1]])).to_f32()
    }))
}

fn single_weight_oracle(fixture: &mut HitScene, gpu: &GpuDevice, frame: &Frame, actual: Vec3) {
    let history = history_center(fixture, gpu, frame);
    let radiance = history.truncate() / frame.pre_exposure;
    assert!(
        (radiance.z - 8.0).abs() < 0.02 && radiance.y.abs() < 0.01,
        "the prior blue emitter is unweighted incoming radiance, not confidence-premultiplied: {history:?}, exposure={}",
        frame.pre_exposure
    );
    let confidence = history.w;
    assert!(
        confidence > 0.2 && confidence < 0.95,
        "the rendered ray must have a measured fractional confidence: {confidence}"
    );
    // The white metal's same BRDF is measured independently with a uniform
    // red catalog radiance of4. No direct/diffuse/emission lights this receiver.
    let brdf_gain = fixture.fallback.x / 4.0;
    let expected = fixture.fallback * (1.0 - confidence) + radiance * (brdf_gain * confidence);
    near(
        actual,
        expected,
        "incoming SSR radiance receives confidence and the shared BRDF exactly once",
    );
    println!(
        "independent SSR history radiance/confidence oracle completed: {history:?}, expected={expected:?}, actual={actual:?}"
    );
}

fn emissive(color: Vec3) -> PbrMaterial {
    PbrMaterial {
        base_color: [0.0, 0.0, 0.0, 1.0],
        roughness: 1.0,
        emissive_color: color.to_array(),
        emissive_strength: 8.0,
        ..Default::default()
    }
}

impl HitScene {
    fn new(gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>, path: RenderingPath) -> Self {
        let config = Config {
            path,
            samples: 1,
            scale: 1.0,
            clustered: true,
        };
        let mut scene = LitScene::new(gpu, shaders, config);
        scene.add_ssr(SsrConfig {
            history_weight: 0.0,
            ..Default::default()
        });
        enabled(&mut scene, false);
        scene.tilt_receiver(Quat::from_rotation_y(55.0_f32.to_radians()));
        scene.paint(PbrMaterial {
            metallic: 1.0,
            roughness: 0.1,
            ..Default::default()
        });
        let material = MaterialId(AssetId::new());
        scene
            .world_mut()
            .resource_mut::<MaterialStore>()
            .insert(material, emissive(Vec3::Z));
        let source = scene.spawn(
            MeshFilter3D {
                mesh: loaded(cube_mesh()),
                lod_meshes: Vec::new(),
            },
            GlobalTransform3D {
                position: Vec3::new(1.15, 0.0, -0.44),
                rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
                scale: Vec3::new(0.12, 3.0, 1.4),
            },
        );
        scene.world_mut().add_component(
            source,
            MeshRenderer3D {
                material,
                casts_shadows: false,
                ..Default::default()
            },
        );
        let probes = packed_probes(&mut scene, vec![solid(Vec3::X * 4.0)], false);
        let frame = scene.render();
        scene
            .world_mut()
            .resource::<FrameTarget>()
            .render_result()
            .unwrap();
        let fallback = physical_center(&frame);
        assert!(
            fallback.x > 0.2 && fallback.y < 0.01 && fallback.z < 0.01,
            "{path:?}: red probe-only receiver control: {fallback:?}"
        );
        assert!(
            source_pixels(&frame, 2) >= 8,
            "{path:?}: actual visible blue emitter must populate the source frame"
        );
        println!("{path:?}: red probe fallback and visible blue source completed: {fallback:?}");
        Self {
            scene,
            source,
            material,
            fallback,
            _probes: probes,
        }
    }

    fn frame(&mut self) -> Frame {
        let frame = self.scene.render();
        self.scene
            .world_mut()
            .resource::<FrameTarget>()
            .render_result()
            .unwrap();
        frame
    }

    fn hit(&mut self, channel: usize, context: &str) -> (Frame, Vec3) {
        let frame = self.frame();
        let value = physical_center(&frame);
        assert!(
            value[channel] > 0.5,
            "{context}: actual SSR hit must replace probe radiance: {value:?}; retained history={:?}",
            {
                let gpu = self.scene.world_mut().resource::<GpuDevice>().clone();
                history_center(self, &gpu, &frame)
            }
        );
        assert!(
            value.x < self.fallback.x * 0.5,
            "{context}: positive confidence must reduce red probe fallback: {value:?}"
        );
        println!("{context}: hit completed: {value:?}");
        (frame, value)
    }

    fn warm(&mut self) -> (Frame, Vec3) {
        enabled(&mut self.scene, true);
        let cold = physical_center(&self.frame());
        near(cold, self.fallback, "cold history binds confidence zero");
        self.hit(2, "successfully retained previous blue scene colour")
    }

    fn repaint(&mut self, color: Vec3) {
        assert_eq!(
            self.scene
                .world_mut()
                .get_component::<MeshRenderer3D>(self.source)
                .unwrap()
                .material,
            self.material
        );
        self.scene
            .world_mut()
            .resource_mut::<MaterialStore>()
            .insert(self.material, emissive(color));
    }

    fn fallback_frame(&mut self, context: &str) -> Frame {
        let frame = self.frame();
        let value = physical_center(&frame);
        near(value, self.fallback, context);
        println!("{context}: probe fallback completed: {value:?}");
        frame
    }
}

fn check_previous_color(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for path in [RenderingPath::Forward, RenderingPath::Deferred] {
        let mut fixture = HitScene::new(gpu, &shaders, path);
        let (blue_frame, blue) = fixture.warm();
        single_weight_oracle(&mut fixture, gpu, &blue_frame, blue);
        fixture.repaint(Vec3::Y);
        let (changed, still_blue) =
            fixture.hit(2, "first changed-source frame reads previous blue");
        assert!(
            source_pixels(&changed, 1) >= 8,
            "current frame must already contain the green emitter"
        );
        assert!(
            still_blue.y < 0.01,
            "current green scene colour must not leak into this reflection: {still_blue:?}"
        );
        near(
            still_blue,
            blue,
            "source mutation retains exactly one frame of scene colour latency",
        );
        let (green_frame, green) = fixture.hit(1, "next frame reads successfully retained green");
        assert!(
            green.z < 0.01,
            "superseded blue source must retire: {green:?}"
        );
        fixture.scene.set_exposure(2.0);
        let (exposed, physical) = fixture.hit(1, "actual source pre-exposure is rescaled once");
        assert!(
            (exposed.pre_exposure / green_frame.pre_exposure - 0.25).abs() < 0.00001,
            "fixed EV change must alter the actual measured pre-exposure"
        );
        near(
            physical,
            green,
            "physical SSR radiance survives an actual exposure change",
        );
        pose::check(&mut fixture);

        enabled(&mut fixture.scene, false);
        fixture.fallback_frame("disabled SSR preserves ordinary probe shading");
        enabled(&mut fixture.scene, true);
        fixture.fallback_frame("a gapped source frame cannot be reused");
        fixture.hit(1, "successful frame after the gap restores green");
        // Give the resized green card its own camera-facing orientation for
        // this separate shape-history recovery positive.
        {
            let entity = fixture.source;
            let source = fixture
                .scene
                .world_mut()
                .get_component_mut::<GlobalTransform3D>(entity)
                .unwrap();
            source.position = Vec3::new(1.05, 0.0, -0.44);
            source.rotation = Quat::IDENTITY;
            source.scale = Vec3::new(0.5, 3.0, 0.02);
        }
        fixture
            .scene
            .world_mut()
            .resource_mut::<RenderTargetSettings>()
            .render_scale = 0.5;
        let shape = fixture.fallback_frame("shape reset rejects retained source colour");
        assert_eq!((shape.width, shape.height), (32, 32));
        assert!(
            source_pixels(&shape, 1) >= 8,
            "the actual32px source frame must contain the green card before recovery"
        );
        fixture.hit(1, "matching newly retained shape restores green");
        check_without_environment(&mut fixture, gpu);
    }
}

fn check_without_environment(fixture: &mut HitScene, gpu: &GpuDevice) {
    // Compare the source and BRDF at the current HDR stage, before TAA mixes
    // this newly enabled reflection with the preceding black fallback.
    let observer = crate::lighting::direct::probe::PixelProbe;
    let pipeline = fixture
        .scene
        .world_mut()
        .resource_mut::<acacia_render::RenderPipeline>();
    assert!(pipeline.remove_feature(acacia_render::RenderFeature::id(&observer)));
    let temporal = pipeline.feature_index("acacia::temporal_aa").unwrap();
    pipeline.insert_feature(temporal, Box::new(observer));
    enabled(&mut fixture.scene, false);
    let reference = physical_center(&fixture.frame());
    assert!(
        reference.x > 0.2 && reference.y < 0.01 && reference.z < 0.01,
        "current shape/exposure must still measure the red probe BRDF: {reference:?}"
    );
    let brdf_gain = reference.x / 4.0;
    let probes: Vec<_> = fixture._probes.iter().map(|probe| probe.entity).collect();
    for entity in probes {
        fixture.scene.despawn(entity);
    }
    let _ = fixture
        .scene
        .world_mut()
        .remove_resource::<acacia_light3d::EnvironmentLighting>();
    let lookup_size = fixture
        .scene
        .world_mut()
        .resource::<acacia_material::LightingGroup>()
        .lookup()
        .texture
        .size();
    assert_eq!(
        lookup_size,
        acacia_gpu::Extent3d {
            width: 256,
            height: 256,
            depth_or_array_layers: 3,
        }
    );
    let empty = fixture.frame();
    assert!(
        physical_center(&empty).abs().max_element() < 0.0001,
        "no sky/probes and disabled SSR must leave the nonemissive metal black"
    );
    assert!(
        source_pixels(&empty, 1) >= 8,
        "the green emissive source remains actually visible"
    );
    assert!(
        fixture
            .scene
            .world_mut()
            .get_resource::<acacia_light3d::EnvironmentLighting>()
            .is_none()
    );
    assert_eq!(
        fixture
            .scene
            .world_mut()
            .resource::<acacia_material::LightingGroup>()
            .lookup()
            .texture
            .size(),
        lookup_size,
        "disabled SSR retains the one canonical lookup"
    );
    let mut active = 0;
    fixture
        .scene
        .world_mut()
        .query_each::<(&acacia_light3d::ReflectionProbe,), acacia_ecs::Active, ()>(|_| active += 1);
    assert_eq!(active, 0, "no authored reflection probe remains");

    enabled(&mut fixture.scene, true);
    assert!(
        physical_center(&fixture.frame()).abs().max_element() < 0.0001,
        "standalone cold SSR retains black fallback"
    );
    let frame = fixture.frame();
    let actual = physical_center(&frame);
    let history = history_center(fixture, gpu, &frame);
    let radiance = history.truncate() / frame.pre_exposure;
    println!(
        "standalone SSR no-sky/no-probe graph/history completed: incoming={radiance:?}, confidence={}, output={actual:?}",
        history.w
    );
    assert!(
        (radiance.y - 8.0).abs() < 0.02 && history.w > 0.2 && history.w < 0.95,
        "the real trace must first witness the unweighted prior green source: {history:?}"
    );
    assert!(
        actual.y > 0.5 && actual.x < 0.01 && actual.z < 0.01,
        "SSR must light the metal without a sky or probe supplying its BRDF LUT: {actual:?}"
    );
    near(
        actual,
        radiance * (history.w * brdf_gain),
        "standalone incoming radiance receives the independently measured BRDF and confidence once",
    );
}

fn check_failed_producers(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    let mut fixture = HitScene::new(gpu, &shaders, RenderingPath::Deferred);
    fixture.warm();
    let pipeline = fixture
        .scene
        .world_mut()
        .remove_resource::<DeferredLightingPipelineRes>()
        .unwrap();
    fixture.frame(); // The real opaque callback catches its missing required resource.
    fixture.scene.world_mut().insert_resource(pipeline);
    fixture.fallback_frame("caught opaque-producer error cannot publish source history");
    fixture.hit(2, "opaque producer recovery publishes a fresh source");

    let filtered = Arc::new(
        ShaderLibrary::from_packages(
            shaders
                .iter()
                .filter(|(key, _)| key.shader != "depth_copy")
                .map(|(key, package)| (key.clone(), package.clone())),
        )
        .unwrap(),
    );
    assert_eq!(
        filtered.len() + 1,
        shaders.len(),
        "omit exactly the real depth-copy package"
    );
    let original = fixture
        .scene
        .world_mut()
        .remove_resource::<ShaderVariantCache>()
        .unwrap();
    fixture
        .scene
        .world_mut()
        .insert_resource(ShaderVariantCache::new(filtered));
    let failed_depth = physical_center(&fixture.frame());
    near(
        failed_depth,
        fixture.fallback,
        "failed current depth producer immediately binds confidence zero",
    );
    let _ = fixture
        .scene
        .world_mut()
        .remove_resource::<ShaderVariantCache>()
        .unwrap();
    fixture.scene.world_mut().insert_resource(original);
    fixture.fallback_frame("caught depth-copy encoding error cannot publish source history");
    fixture.hit(2, "depth producer recovery publishes a fresh source");

    let profile = loaded(DiffusionProfile {
        scatter_color: Vec3::new(1.0, 0.4, 0.15),
        scatter_distance: 0.3,
        ..Default::default()
    });
    {
        let store = fixture.scene.world_mut().resource_mut::<MaterialStore>();
        let material = store.get_mut::<PbrMaterial>(fixture.material).unwrap();
        material.diffusion_profile = Some(profile);
        material.subsurface_mask = 1.0;
    }
    acacia_render::config::insert_feature_in_canonical_order(
        fixture
            .scene
            .world_mut()
            .resource_mut::<acacia_render::RenderPipeline>(),
        Box::new(SubsurfaceFeature::new()),
    );
    fixture.hit(2, "successful SSS producer retains the visible blue source");
    let filtered = Arc::new(
        ShaderLibrary::from_packages(
            shaders
                .iter()
                .filter(|(key, _)| key.shader != "subsurface")
                .map(|(key, package)| (key.clone(), package.clone())),
        )
        .unwrap(),
    );
    assert!(
        filtered.len() < shaders.len(),
        "omit the actual required SSS packages"
    );
    let original = fixture
        .scene
        .world_mut()
        .remove_resource::<ShaderVariantCache>()
        .unwrap();
    fixture
        .scene
        .world_mut()
        .insert_resource(ShaderVariantCache::new(filtered));
    fixture.frame(); // The enabled real SSS callback catches its missing package.
    fixture
        .scene
        .world_mut()
        .remove_resource::<ShaderVariantCache>()
        .unwrap();
    fixture.scene.world_mut().insert_resource(original);
    fixture.fallback_frame("caught SSS producer error cannot publish source history");
    fixture.hit(2, "SSS producer recovery publishes a fresh source");
}

pub(super) fn each_device(check: fn(&GpuDevice)) {
    for (role, gpu) in [
        ("native", acacia_gpu_test_support::linked_gpu()),
        (
            "portable",
            crate::render3d_bindings::render3d::portable_gpu(),
        ),
    ]
    .into_iter()
    .filter_map(|(role, gpu)| gpu.map(|gpu| (role, gpu)))
    {
        println!("SSR prior-colour backend role: {role}");
        check(&gpu);
    }
}

#[test]
fn ssr_hits_use_previous_scene_color_and_actual_pre_exposure() {
    each_device(check_previous_color);
}

#[test]
fn ssr_rejects_caught_required_producer_errors_and_recovers() {
    each_device(check_failed_producers);
}
