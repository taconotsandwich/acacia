//! Material values down to the pixels. Objects that share one material and
//! override some of its properties each draw their own values, their neighbors
//! the material's; and a color looks the same wherever it is authored.

use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::App;
use acacia_core::engine::{TextureRefParts, ToGlam, ToScript, texture_ref_from_parts};
use acacia_core::{
    AlphaMode, AssetId, AssetRef, Color, CompareFunction, Entity, FrontFace, TextureColorSpace, Vector4,
};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::{GpuDevice, RuntimeTextureRegistry, TextureFormat};
use acacia_light3d::DirectionalLight3D;
use acacia_line::LineRenderer;
use acacia_material::{
    AuthoredMaterialAsset, AuthoredMaterialStore, LitMaterial, Material, MaterialStore, OpaqueBatches, OpaqueBucket,
    PbrMaterial, StylizedMaterial, UnlitMaterial,
};
use acacia_render::material::{
    MaterialBlendMode, MaterialCullMode, MaterialInstanceTexture, MaterialPass, MaterialPassTag, MaterialProperty,
    MaterialPropertyKind, MaterialSampler, MaterialShader, MaterialTextureBinding,
};
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderer, BlitDesc, FrameTarget, GraphTextureDesc, RenderGraph, RenderGraphContext,
    RenderPassEvent, RenderStateBlock, RendererListDesc,
};
use acacia_render3d::engine::{
    MaterialBindingLayouts, MaterialOverrideValue, apply_clear, apply_clear_all, apply_set, check_set_texture,
    check_set_uniform, property_check, world_renderer_material,
};
use acacia_render3d::{
    Camera3D, MaterialId, MaterialOverrides, MaterialPropertyKey, MeshFilter, MeshRenderer, lit_material_keys,
    pbr_material_keys, stylized_material_keys, unlit_material_keys,
};
use acacia_rhi::{GraphicsLimits, ShaderStages};
use acacia_shader::{ShaderVariantSet, VariantKey};
use glam::{Quat, Vec2, Vec3, Vec4};

use crate::motion_vectors::{covering, spawn_cube};
use crate::scene_fixture::{Pixel, composed_mixed_app, look_orthographically, pixel, render};

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// A color whose channels all differ, as the texel of an sRGB texture.
const TINT: [u8; 4] = [230, 120, 60, 255];

/// The color a material holds for the sRGB texel `texel`.
fn color(texel: [u8; 4]) -> Color {
    let [r, g, b, a] = texel.map(|channel| f32::from(channel) / 255.0);
    Color::new(r, g, b, a)
}

/// The left edges of the cubes a scene draws, 16 pixels wide each.
const LEFT_EDGES: [f32; 3] = [4.0, 24.0, 44.0];

/// The tag of a pass that only a project's own render graph draws.
const CUSTOM_TAG: &str = "test_custom";

/// The pass of [`tinted_material`] that shades a blit.
const BLIT_PASS: u32 = 1;

/// A surface that multiplies its tint and gain with one texel of its texture,
/// over a mesh or over the whole target.
const TINTED_SURFACE: ShaderVariantSet = ShaderVariantSet {
    name: "test_tinted_authored_surface",
    root_path: "shaders/tests/tinted_authored.wgsl",
    root_source: r#"#import "../common/uniforms.wgsl"
#import "../common/instance.wgsl"

struct Tinted {
    tint: vec4<f32>,
    gain: vec4<f32>,
};

@group(2) @binding(1) var<storage, read> instances: array<InstanceData>;
@group(3) @binding(0) var<uniform> material: Tinted;
@group(3) @binding(1) var map: texture_2d<f32>;
@group(3) @binding(2) var map_sampler: sampler;

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @builtin(instance_index) instance_index: u32,
) -> @builtin(position) vec4<f32> {
    let model = instances[instance_index].model_matrix;
    return camera.view_proj * (model * vec4<f32>(position, 1.0));
}

@vertex
fn vs_blit(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    let texel = textureSampleLevel(map, map_sampler, vec2<f32>(0.5), 0.0);
    return vec4<f32>(material.tint.rgb * material.gain.rgb * texel.rgb, 1.0);
}
"#,
    includes: acacia_material::shader_registry::OBJECT_MOTION.includes,
    define_sets: &[&[]],
};

struct Scene<'a> {
    gpu: &'a GpuDevice,
    app: App,
    target: FrameTarget,
    camera: Entity,
}

impl<'a> Scene<'a> {
    fn new(gpu: &'a GpuDevice) -> Self {
        let (mut app, target, camera) = composed_mixed_app(gpu, false, &[("test_tinted", &[TINTED_SURFACE])], false, 1);
        look_orthographically(&mut app, camera);
        Self {
            gpu,
            app,
            target,
            camera,
        }
    }

    /// A directional light of `color` that shines along the view.
    fn light(&mut self, color: Color) {
        let world = &mut self.app.world;
        let light = world.spawn();
        world.add_component(light, DirectionalLight3D::default().with_color(color).unwrap());
        world.add_component(
            light,
            acacia_ecs::engine::world_transform_3d(
                Vec3::new(0.0, 0.0, 111.0),
                Quat::from_rotation_y(std::f32::consts::PI),
                Vec3::ONE,
            ),
        );
    }

    /// Three cubes side by side that share `material`.
    fn cubes(&mut self, material: impl Material) -> [Entity; 3] {
        let [first, second, third] = LEFT_EDGES.map(|x| Vec2::new(x, 24.0));
        let cube = spawn_cube(&mut self.app, material, first);
        [cube, self.beside(cube, second), self.beside(cube, third)]
    }

    /// A cube with the mesh and material of `cube`, its corner at `min`.
    fn beside(&mut self, cube: Entity, min: Vec2) -> Entity {
        let world = &mut self.app.world;
        let mesh = world.get_component::<MeshFilter>(cube).unwrap().clone();
        let material = world_renderer_material(world, cube).unwrap();
        let entity = world.spawn();
        world.add_component(entity, mesh);
        world.add_component(entity, MeshRenderer::default().with_material(material.into()));
        world.add_component(entity, covering(min));
        entity
    }

    fn set(&mut self, entity: Entity, key: MaterialPropertyKey, value: MaterialOverrideValue) {
        let world = &mut self.app.world;
        let material = world_renderer_material(world, entity).unwrap();
        let property = {
            let layouts = world.resource::<MaterialBindingLayouts>();
            property_check(&layouts, material, key, value.kind()).unwrap()
        };
        let overrides = &mut *world.get_component_mut::<MaterialOverrides>(entity).unwrap();
        let write = match value {
            MaterialOverrideValue::Uniform { kind, words } => check_set_uniform(overrides, property, key, kind, words),
            MaterialOverrideValue::Texture(texture) => check_set_texture(overrides, property, key, texture),
        };
        apply_set(overrides, write.unwrap());
    }

    fn set_color(&mut self, entity: Entity, key: MaterialPropertyKey, color: [f32; 4]) {
        let words = color.map(f32::to_bits);
        let kind = MaterialPropertyKind::Color;
        self.set(entity, key, MaterialOverrideValue::Uniform { kind, words });
    }

    /// Set `key` to a runtime texture that is `texel` all over.
    fn set_texture(&mut self, entity: Entity, key: MaterialPropertyKey, texel: [u8; 4]) {
        let mut registry = self.app.world.resource_mut::<RuntimeTextureRegistry>();
        let format = TextureFormat::Rgba8UnormSrgb;
        let texture = registry.create(2, 2, format, &GraphicsLimits::default()).unwrap();
        registry.set_pixels(texture, &texel.repeat(4)).unwrap();
        let texture = texture_ref_from_parts(TextureRefParts::RuntimeTexture(texture.value()));
        self.set(entity, key, MaterialOverrideValue::Texture(texture));
    }

    /// Draw one frame and read the middle of each cube.
    fn shown(&mut self) -> [[u8; 4]; 3] {
        let pixels = render(&mut self.app, &self.target, self.gpu);
        LEFT_EDGES.map(|left| pixel(&pixels, left as u32 + 8))
    }

    /// Draw one frame and check the color each cube shows.
    fn draws(&mut self, want: [Pixel; 3], case: &str) {
        for ((left, want), got) in LEFT_EDGES.into_iter().zip(want).zip(self.shown()) {
            assert!(want.matches(got), "{case}: the cube at {left} is {got:?}, not {want:?}");
        }
    }
}

#[test]
fn objects_that_share_a_built_in_material_draw_their_own_overrides() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let blue = Color::new(0.0, 0.0, 1.0, 1.0);
    let mut scene = Scene::new(&gpu);
    for alpha_mode in [AlphaMode::Opaque, AlphaMode::Blend] {
        let case = format!("{alpha_mode:?}");
        let material = UnlitMaterial::default()
            .with_base_color(blue)
            .with_alpha_mode(alpha_mode);
        let cubes = scene.cubes(material);
        // Written before the material's layout is published, and held till then.
        scene.set_color(cubes[1], unlit_material_keys::BASE_COLOR, GREEN);
        scene.set_color(cubes[2], unlit_material_keys::BASE_COLOR, [1.0; 4]);
        scene.set_texture(cubes[2], unlit_material_keys::ALBEDO_TEXTURE, [0, 255, 0, 255]);
        scene.draws([Pixel::Bluish, Pixel::Greenish, Pixel::Greenish], &case);

        scene.set_color(cubes[0], unlit_material_keys::BASE_COLOR, GREEN);
        for cube in &cubes[1..] {
            let overrides = &mut *scene.app.world.get_component_mut::<MaterialOverrides>(*cube).unwrap();
            apply_clear_all(overrides);
        }
        scene.draws([Pixel::Greenish, Pixel::Bluish, Pixel::Bluish], &case);
        for cube in cubes {
            scene.app.world.despawn(cube);
        }
    }
}

#[test]
fn g_buffer_and_stylized_objects_draw_their_own_overrides() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    let exposure = Camera3D::default().exposure();
    let glow = PbrMaterial::default()
        .with_base_color(Color::BLACK)
        .with_emissive_color([0.0, 0.0, 1.0])
        .with_emissive_strength(1.0 / exposure.exposure_multiplier_at(exposure.ev100));
    let cubes = scene.cubes(glow);
    let kind = MaterialPropertyKind::Vec3;
    let words = [0.0f32, 1.0, 0.0, 0.0].map(f32::to_bits);
    scene.set(
        cubes[1],
        pbr_material_keys::EMISSIVE_COLOR,
        MaterialOverrideValue::Uniform { kind, words },
    );
    scene.draws([Pixel::Bluish, Pixel::Greenish, Pixel::Bluish], "G-buffer");
    for cube in cubes {
        scene.app.world.despawn(cube);
    }

    scene.light(Color::WHITE);
    let blue = Color::new(0.0, 0.0, 1.0, 1.0);
    let cubes = scene.cubes(StylizedMaterial::default().with_base_color(blue).with_shade_color(blue));
    for key in [stylized_material_keys::BASE_COLOR, stylized_material_keys::SHADE_COLOR] {
        scene.set_color(cubes[2], key, GREEN);
    }
    scene.draws([Pixel::Bluish, Pixel::Bluish, Pixel::Greenish], "stylized");
}

/// Draw the cubes of one built-in kind in `texel` three ways, one after the
/// other, as a cube's place in the view decides its highlight: as an sRGB
/// texture on the white material `material` makes, as an override of its base
/// color, and as the base color of the material.
fn draw_one_color<M: Material>(
    scene: &mut Scene<'_>,
    texel: [u8; 4],
    material: impl Fn(Color) -> M,
    base_color: MaterialPropertyKey,
    albedo_texture: MaterialPropertyKey,
) {
    let cubes = scene.cubes(material(Color::WHITE));
    for cube in cubes {
        scene.set_texture(cube, albedo_texture, texel);
    }
    let texture = scene.shown();
    let tint = color(texel);
    for cube in cubes {
        apply_clear_all(&mut scene.app.world.get_component_mut::<MaterialOverrides>(cube).unwrap());
        scene.set_color(cube, base_color, [tint.r(), tint.g(), tint.b(), tint.a()]);
    }
    let overridden = scene.shown();
    let tinted = MaterialId(AssetId::new());
    let world = &mut scene.app.world;
    world.resource_mut::<MaterialStore>().insert(tinted, material(tint));
    for cube in cubes {
        apply_clear_all(&mut world.get_component_mut::<MaterialOverrides>(cube).unwrap());
        world
            .get_component_mut::<MeshRenderer>(cube)
            .unwrap()
            .set_material(tinted.into());
    }
    let own = scene.shown();
    let kind = std::any::type_name::<M>();
    assert_eq!(own, overridden, "{kind}: a material of {texel:?} beside an override");
    // A texture unit decodes sRGB itself, to within a step of rounding.
    let rounding = u8::from(texel == TINT);
    assert!(
        own.as_flattened()
            .iter()
            .zip(texture.as_flattened())
            .all(|(own, texture)| own.abs_diff(*texture) <= rounding),
        "{kind}: a material of {texel:?} draws {own:?}, a texture of it {texture:?}"
    );
    for cube in cubes {
        scene.app.world.despawn(cube);
    }
}

#[test]
fn a_base_color_draws_what_a_texture_of_it_draws() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    scene.light(Color::WHITE);
    for texel in [TINT, [255; 4], [0, 0, 0, 255]] {
        draw_one_color(
            &mut scene,
            texel,
            |color| UnlitMaterial::default().with_base_color(color),
            unlit_material_keys::BASE_COLOR,
            unlit_material_keys::ALBEDO_TEXTURE,
        );
        draw_one_color(
            &mut scene,
            texel,
            |color| LitMaterial::default().with_base_color(color),
            lit_material_keys::BASE_COLOR,
            lit_material_keys::ALBEDO_TEXTURE,
        );
        draw_one_color(
            &mut scene,
            texel,
            |color| PbrMaterial::default().with_base_color(color),
            pbr_material_keys::BASE_COLOR,
            pbr_material_keys::ALBEDO_TEXTURE,
        );
        draw_one_color(
            &mut scene,
            texel,
            |color| StylizedMaterial::default().with_base_color(color),
            stylized_material_keys::BASE_COLOR,
            stylized_material_keys::ALBEDO_TEXTURE,
        );
    }
}

#[test]
fn a_tint_on_the_material_draws_what_the_same_tint_on_the_light_draws() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shown = |light, base_color| {
        let mut scene = Scene::new(&gpu);
        scene.light(light);
        scene.cubes(LitMaterial::default().with_base_color(base_color));
        scene.shown()[0]
    };
    let tint = color(TINT);
    let on_the_material = shown(Color::WHITE, tint);
    assert_eq!(on_the_material, shown(tint, Color::WHITE));
    assert_ne!(on_the_material, shown(Color::WHITE, Color::WHITE));
}

/// The reference is a material's color, which the engine decodes as it does
/// these two: a texture unit decodes sRGB itself, to within a step.
#[test]
fn a_clear_color_and_a_line_draw_what_a_material_of_their_color_draws() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for texel in [TINT, [255; 4], [0, 0, 0, 255]] {
        let mut scene = Scene::new(&gpu);
        let tint = color(texel);
        scene
            .app
            .world
            .get_component_mut::<Camera3D>(scene.camera)
            .unwrap()
            .set_clear_color(tint);
        let cubes = scene.cubes(UnlitMaterial::default());
        scene.set_color(
            cubes[0],
            unlit_material_keys::BASE_COLOR,
            [tint.r(), tint.g(), tint.b(), tint.a()],
        );
        // The clear color shows where the second cube was, a line over the
        // white third one.
        scene.app.world.despawn(cubes[1]);
        let at = *scene.app.world.get_component::<WorldTransform3D>(cubes[2]).unwrap();
        let line = scene.app.world.spawn();
        scene.app.world.add_component(
            line,
            LineRenderer::default()
                .with_positions(vec![
                    (at.position().to_glam() + Vec3::new(0.0, -8.0, 8.0)).to_script(),
                    (at.position().to_glam() + Vec3::new(0.0, 8.0, 8.0)).to_script(),
                ])
                .unwrap()
                .with_start_width(8.0)
                .unwrap()
                .with_end_width(8.0)
                .unwrap()
                .with_start_color(tint)
                .with_end_color(tint),
        );
        let [material, cleared, line] = scene.shown();
        assert_eq!(cleared, material, "a clear color of {texel:?}");
        assert_eq!(line, material, "a line of {texel:?}");
    }
}

/// Draws the materials of [`CUSTOM_TAG`] over the scene, with the material
/// property `gain` set for the whole pass when there is one.
struct CustomPass {
    gain: Option<Vec4>,
}

impl AcaciaRenderFeature for CustomPass {
    fn id(&self) -> &'static str {
        "test::custom_pass"
    }

    fn name(&self) -> &str {
        "Custom pass"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterOpaques)
    }

    fn add_passes(&self, graph: &mut RenderGraph, _: &RenderGraphContext<'_>) {
        let color = graph.camera_color().unwrap();
        let depth = graph.camera_depth().unwrap();
        graph
            .add_raster_pass("custom_pass", |pass| {
                pass.write_color(color)?;
                pass.write_depth(depth)?;
                if let Some(gain) = self.gain {
                    pass.set_global_vector("gain", gain.to_script())?;
                }
                pass.draw_renderer_list(RendererListDesc::new(MaterialPassTag::new(CUSTOM_TAG)))
            })
            .unwrap();
    }
}

impl acacia_render::engine::NativeRenderFeature for CustomPass {}

/// Blits a white texture over the scene, times `tint` and in `material`.
struct TintedBlit {
    tint: Vector4,
    material: AssetRef<acacia_render::material::Material>,
    pass_index: u32,
}

impl AcaciaRenderFeature for TintedBlit {
    fn id(&self) -> &'static str {
        "test::tinted_blit"
    }

    fn name(&self) -> &str {
        "Tinted blit"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterOpaques)
    }

    fn add_passes(&self, graph: &mut RenderGraph, _: &RenderGraphContext<'_>) {
        let color = graph.camera_color().unwrap();
        let white = graph
            .create_texture(GraphTextureDesc::new("test_white", TextureFormat::Rgba16Float))
            .unwrap();
        graph
            .add_raster_pass("white", |pass| pass.write_color_cleared(white, Vector4::ONE))
            .unwrap();
        graph
            .add_raster_pass("tinted_blit", |pass| {
                pass.blit(
                    BlitDesc::new(white, color)
                        .with_tint(self.tint)
                        .with_material(self.material)
                        .with_pass_index(self.pass_index),
                )
            })
            .unwrap();
    }
}

impl acacia_render::engine::NativeRenderFeature for TintedBlit {}

/// A material over [`TINTED_SURFACE`] drawn in the pass `tag`, with `tint`,
/// `gain` in every channel and no texture. Its second pass is [`BLIT_PASS`].
fn tinted_material(tag: MaterialPassTag, tint: [f32; 4], gain: f32) -> AuthoredMaterialAsset {
    let id = AssetId::new();
    let map = MaterialTextureBinding {
        binding: 1,
        sampler_binding: 2,
        visibility: ShaderStages::FRAGMENT,
        color_space: TextureColorSpace::Srgb,
    };
    let kind = MaterialPropertyKind::Color;
    let shader = MaterialShader {
        schema: acacia_render::material::MATERIAL_SHADER_SCHEMA,
        shader: AssetRef::new(id),
        abi_digest: [0; 32],
        interface_digest: [0; 32],
        descriptor_digest: [5; 32],
        uniform_size: 32,
        uniform_visibility: ShaderStages::FRAGMENT,
        properties: vec![
            MaterialProperty::uniform("tint", kind, 0, kind.default_value()),
            MaterialProperty::uniform("gain", kind, 16, kind.default_value()),
            MaterialProperty::texture_binding("map", AssetId::NIL, map),
        ],
        samplers: vec![MaterialSampler {
            name: "map_sampler".to_string(),
            binding: map.sampler_binding,
            visibility: map.visibility,
            state: Default::default(),
        }],
        render: acacia_render::material::MaterialShaderRender::Passes {
            passes: [
                ("tinted", tag, "vs_main"),
                ("blit", MaterialPassTag::new("test_blit"), "vs_blit"),
            ]
            .map(|(name, tag, vertex_entry)| MaterialPass {
                name: name.to_string(),
                tag,
                vertex_entry: vertex_entry.to_string(),
                fragment_entry: Some("fs_main".to_string()),
                cull: MaterialCullMode::Back,
                front_face: FrontFace::Ccw,
                depth_compare: CompareFunction::LessEqual,
                depth_write: true,
                blend: MaterialBlendMode::Opaque,
            })
            .to_vec(),
        },
    };
    let instance = acacia_render::engine::material_instance_from_data(acacia_render::engine::MaterialInstanceData {
        surface: None,
        shader: AssetRef::new(id),
        shader_descriptor_digest: shader.descriptor_digest,
        value_digest: [6; 32],
        uniform_words: [tint, [gain; 4]].concat().into_iter().map(f32::to_bits).collect(),
        textures: vec![MaterialInstanceTexture {
            name: "map".to_string(),
            binding: map.binding,
            sampler_binding: map.sampler_binding,
            color_space: map.color_space,
            texture: AssetRef::new(AssetId::NIL),
        }],
    });
    let variant = VariantKey::new(TINTED_SURFACE.name, BTreeSet::new());
    AuthoredMaterialAsset::new(
        Arc::new(instance),
        Arc::new(shader),
        Arc::new(acacia_shader::engine::new_shader(variant)),
        vec![None],
    )
}

/// Add a project `material` to the scene.
fn insert_project_material(scene: &mut Scene<'_>, material: AuthoredMaterialAsset) -> MaterialId {
    let world = &mut scene.app.world;
    // With a server the material sync keeps only the materials it catalogs.
    world.remove_resource::<acacia_loader::AssetServer>();
    let id = MaterialId(AssetId::new());
    world.resource_mut::<AuthoredMaterialStore>().insert(id, material);
    id
}

/// Draw three cubes in `material`: the first as the material is, the second
/// with its tint overridden, the third with its tint and its texture.
fn draw_project_overrides(scene: &mut Scene<'_>, material: AuthoredMaterialAsset, case: &str) {
    let id = insert_project_material(scene, material);
    let cubes = scene.cubes(UnlitMaterial::default());
    for cube in cubes {
        let world = &mut scene.app.world;
        world
            .get_component_mut::<MeshRenderer>(cube)
            .unwrap()
            .set_material(id.into());
    }
    let (tint, map) = (MaterialPropertyKey::new("tint"), MaterialPropertyKey::new("map"));
    scene.set_color(cubes[1], tint, GREEN);
    scene.set_color(cubes[2], tint, [1.0; 4]);
    scene.set_texture(cubes[2], map, [0, 255, 0, 255]);
    scene.draws([Pixel::Bluish, Pixel::Greenish, Pixel::Greenish], case);

    scene.set_texture(cubes[2], map, [0, 0, 255, 255]);
    scene.draws([Pixel::Bluish, Pixel::Greenish, Pixel::Bluish], case);
}

#[test]
fn objects_that_share_a_project_material_draw_their_own_overrides() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    draw_project_overrides(
        &mut scene,
        tinted_material(MaterialPassTag::OPAQUE, BLUE, 1.0),
        "opaque",
    );
}

#[test]
fn a_projects_own_pass_draws_each_objects_overrides_under_its_pass_globals() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The material whose own gain is zero shows only through the pass's.
    for (material_gain, pass_gain) in [(1.0, None), (0.0, Some(Vec4::ONE))] {
        let mut scene = Scene::new(&gpu);
        let pass = Box::new(CustomPass { gain: pass_gain });
        scene.app.world.resource_mut::<AcaciaRenderer>().add_feature(pass);
        let material = tinted_material(MaterialPassTag::new(CUSTOM_TAG), BLUE, material_gain);
        draw_project_overrides(&mut scene, material, &format!("pass gain {pass_gain:?}"));
    }
}

#[test]
fn a_project_shader_and_an_engine_material_of_one_color_draw_alike() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let tint = color(TINT);
    let channels = [tint.r(), tint.g(), tint.b(), tint.a()];
    // Drawn as an opaque, in the project's own pass, and there under a pass
    // global, a plain vector that reaches the shader as it is.
    let custom = MaterialPassTag::new(CUSTOM_TAG);
    for (tag, material_gain, pass_gain) in [
        (MaterialPassTag::OPAQUE, 1.0, None),
        (custom.clone(), 1.0, None),
        (custom, 0.0, Some(Vec4::ONE)),
    ] {
        let case = format!("{tag:?}, pass gain {pass_gain:?}");
        let mut scene = Scene::new(&gpu);
        let pass = Box::new(CustomPass { gain: pass_gain });
        scene.app.world.resource_mut::<AcaciaRenderer>().add_feature(pass);
        let cubes = scene.cubes(UnlitMaterial::default().with_base_color(tint));
        for (cube, own) in [(cubes[1], channels), (cubes[2], [1.0; 4])] {
            let material = tinted_material(tag.clone(), own, material_gain);
            let id = insert_project_material(&mut scene, material);
            let world = &mut scene.app.world;
            world
                .get_component_mut::<MeshRenderer>(cube)
                .unwrap()
                .set_material(id.into());
        }
        scene.set_color(cubes[2], MaterialPropertyKey::new("tint"), channels);
        let [engine, own, overridden] = scene.shown();
        assert_eq!(own, engine, "{case}: the material's own color");
        assert_eq!(overridden, engine, "{case}: an object's override");
    }
}

#[test]
fn a_blit_tint_is_the_same_linear_factor_in_every_material() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let tint = color(TINT);
    let channels = [tint.r(), tint.g(), tint.b(), tint.a()];
    let mut scene = Scene::new(&gpu);
    scene.cubes(UnlitMaterial::default().with_base_color(tint));
    let in_the_color = scene.shown()[0];
    let mut scene = Scene::new(&gpu);
    scene.cubes(UnlitMaterial::default().with_base_color(Color::from_linear(Vector4::from_array(channels))));
    let in_the_linear_factor = scene.shown()[0];
    assert_ne!(in_the_color, in_the_linear_factor);

    let blit = |base: [f32; 4], tint: Vector4, project: bool| {
        let mut scene = Scene::new(&gpu);
        let (material, pass_index) = if project {
            let material = tinted_material(MaterialPassTag::OPAQUE, base, 1.0);
            (insert_project_material(&mut scene, material), BLIT_PASS)
        } else {
            let id = MaterialId(AssetId::new());
            let [r, g, b, a] = base;
            let material = UnlitMaterial::default().with_base_color(Color::new(r, g, b, a));
            scene.app.world.resource_mut::<MaterialStore>().insert(id, material);
            (id, 0)
        };
        let blit = Box::new(TintedBlit {
            tint,
            material: AssetRef::new(material.0),
            pass_index,
        });
        scene.app.world.resource_mut::<AcaciaRenderer>().add_feature(blit);
        scene.shown()[0]
    };
    assert_eq!(
        blit([1.0; 4], Vector4::from_array(channels), false),
        in_the_linear_factor,
        "an Unlit material"
    );
    assert_eq!(
        blit([1.0; 4], Vector4::from_array(channels), true),
        in_the_linear_factor,
        "a project material"
    );
    assert_eq!(blit(channels, Vector4::ONE, false), in_the_color, "an Unlit color");
}

#[test]
fn uniform_only_overrides_stay_in_one_opaque_batch_and_draw_distinct_colors() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let blue = Color::new(0.0, 0.0, 1.0, 1.0);
    let mut scene = Scene::new(&gpu);
    scene.light(Color::WHITE);

    fn check_kind<M: Material>(
        scene: &mut Scene<'_>,
        material: M,
        bucket: OpaqueBucket,
        base_color: MaterialPropertyKey,
        albedo_texture: MaterialPropertyKey,
        label: &str,
    ) {
        let cubes = scene.cubes(material);
        scene.set_color(cubes[1], base_color, GREEN);
        scene.set_color(cubes[2], base_color, RED);
        scene.draws([Pixel::Bluish, Pixel::Greenish, Pixel::Reddish], label);

        let runs = scene.app.world.resource::<OpaqueBatches>().runs_for(bucket).len();
        assert_eq!(
            runs, 1,
            "{label}: uniform-only overrides must collapse into one draw run"
        );

        // Adding a texture override splits only that cube out; clearing it
        // collapses all three back into one draw run.
        scene.set_color(cubes[2], base_color, [1.0; 4]);
        scene.set_texture(cubes[2], albedo_texture, [255, 0, 0, 255]);
        scene.draws([Pixel::Bluish, Pixel::Greenish, Pixel::Reddish], label);
        assert_eq!(
            scene.app.world.resource::<OpaqueBatches>().runs_for(bucket).len(),
            2,
            "{label}: a texture override splits only its own cube out"
        );

        {
            let overrides = &mut *scene
                .app
                .world
                .get_component_mut::<MaterialOverrides>(cubes[2])
                .unwrap();
            apply_clear(overrides, albedo_texture);
        }
        scene.set_color(cubes[2], base_color, RED);
        scene.draws([Pixel::Bluish, Pixel::Greenish, Pixel::Reddish], label);
        assert_eq!(
            scene.app.world.resource::<OpaqueBatches>().runs_for(bucket).len(),
            1,
            "{label}: clearing the texture override returns to one draw run"
        );

        for cube in cubes {
            scene.app.world.despawn(cube);
        }
    }

    check_kind(
        &mut scene,
        UnlitMaterial::default().with_base_color(blue),
        OpaqueBucket::Unlit,
        unlit_material_keys::BASE_COLOR,
        unlit_material_keys::ALBEDO_TEXTURE,
        "Unlit",
    );
    check_kind(
        &mut scene,
        LitMaterial::default().with_base_color(blue),
        OpaqueBucket::Lit,
        lit_material_keys::BASE_COLOR,
        lit_material_keys::ALBEDO_TEXTURE,
        "Lit",
    );
    check_kind(
        &mut scene,
        PbrMaterial::default().with_base_color(blue),
        OpaqueBucket::GBuffer,
        pbr_material_keys::BASE_COLOR,
        pbr_material_keys::ALBEDO_TEXTURE,
        "Pbr",
    );
    check_kind(
        &mut scene,
        StylizedMaterial::default().with_base_color(blue).with_shade_color(blue),
        OpaqueBucket::Stylized,
        stylized_material_keys::BASE_COLOR,
        stylized_material_keys::ALBEDO_TEXTURE,
        "Stylized",
    );
}

#[test]
fn uniform_override_on_a_textured_material_samples_the_materials_own_texture() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    scene.light(Color::WHITE);

    let tex_handle = acacia_loader::Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&tex_handle));
    assert!(acacia_loader::engine::handle_set_loaded(
        &tex_handle,
        acacia_image::engine::texture_new(1, 1, acacia_image::ImageFormat::Rgba8, vec![0, 255, 0, 255], Vec::new(),),
    ));

    let unlit = UnlitMaterial::default()
        .with_base_color(Color::WHITE)
        .with_albedo_texture(Some(tex_handle.clone()));
    let cubes = scene.cubes(unlit);
    // Green material texture multiplied by yellow (1, 1, 0) stays green,
    // proving the shared table entry still reads the material's own texture.
    scene.set_color(cubes[1], unlit_material_keys::BASE_COLOR, [1.0, 1.0, 0.0, 1.0]);
    scene.draws([Pixel::Greenish, Pixel::Greenish, Pixel::Greenish], "Unlit textured");
    assert_eq!(
        scene
            .app
            .world
            .resource::<OpaqueBatches>()
            .runs_for(OpaqueBucket::Unlit)
            .len(),
        1
    );
    for cube in cubes {
        scene.app.world.despawn(cube);
    }

    let pbr = PbrMaterial::default()
        .with_base_color(Color::WHITE)
        .with_albedo_texture(Some(tex_handle));
    let cubes = scene.cubes(pbr);
    scene.set_color(cubes[1], pbr_material_keys::BASE_COLOR, [1.0, 1.0, 0.0, 1.0]);
    scene.draws([Pixel::Greenish, Pixel::Greenish, Pixel::Greenish], "Pbr textured");
    assert_eq!(
        scene
            .app
            .world
            .resource::<OpaqueBatches>()
            .runs_for(OpaqueBucket::GBuffer)
            .len(),
        1
    );
}

/// Redraws opaque geometry over the scene with a replacing material.
struct OverrideMaterialPass {
    material: AssetRef<acacia_render::material::Material>,
}

impl AcaciaRenderFeature for OverrideMaterialPass {
    fn id(&self) -> &'static str {
        "test::override_material_pass"
    }

    fn name(&self) -> &str {
        "Override material pass"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterOpaques)
    }

    fn add_passes(&self, graph: &mut RenderGraph, _: &RenderGraphContext<'_>) {
        let color = graph.camera_color().unwrap();
        let depth = graph.camera_depth().unwrap();
        graph
            .add_raster_pass("override_material_pass", |pass| {
                pass.write_color_cleared(color, Vector4::UNIT_W)?;
                pass.write_depth(depth)?;
                pass.draw_renderer_list(
                    RendererListDesc::new(MaterialPassTag::OPAQUE)
                        .with_override_material(self.material)
                        .with_override_state(RenderStateBlock::default().with_depth_test(false)),
                )
            })
            .unwrap();
    }
}

impl acacia_render::engine::NativeRenderFeature for OverrideMaterialPass {}

#[test]
fn renderer_list_override_material_ignores_object_uniform_overrides() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    scene.light(Color::WHITE);

    let blue = Color::new(0.0, 0.0, 1.0, 1.0);
    let yellow = Color::new(1.0, 1.0, 0.0, 1.0);
    let is_yellow = |got: [u8; 4]| got[0] > 180 && got[1] > 180 && got[2] < 40;

    let replacing_unlit = MaterialId(AssetId::new());
    scene
        .app
        .world
        .resource_mut::<MaterialStore>()
        .insert(replacing_unlit, UnlitMaterial::default().with_base_color(yellow));
    let replacing_stylized = MaterialId(AssetId::new());
    scene.app.world.resource_mut::<MaterialStore>().insert(
        replacing_stylized,
        StylizedMaterial::default()
            .with_base_color(yellow)
            .with_shade_color(yellow)
            .with_rim_color(Color::BLACK),
    );

    let check = |scene: &mut Scene<'_>,
                 cubes: [Entity; 3],
                 base_color: MaterialPropertyKey,
                 replacing: MaterialId,
                 label: &str| {
        scene.set_color(cubes[1], base_color, GREEN);
        scene.set_color(cubes[2], base_color, RED);
        scene.draws([Pixel::Bluish, Pixel::Greenish, Pixel::Reddish], label);

        scene
            .app
            .world
            .resource_mut::<AcaciaRenderer>()
            .add_feature(Box::new(OverrideMaterialPass {
                material: AssetRef::new(replacing.0),
            }));
        for (left, got) in LEFT_EDGES.into_iter().zip(scene.shown()) {
            assert!(
                is_yellow(got),
                "{label}: override material pass cube at {left} is {got:?}, expected yellow"
            );
        }

        scene
            .app
            .world
            .resource_mut::<AcaciaRenderer>()
            .remove_feature("test::override_material_pass");
        scene.draws([Pixel::Bluish, Pixel::Greenish, Pixel::Reddish], label);
        for cube in cubes {
            scene.app.world.despawn(cube);
        }
    };

    // Same kind: Unlit cubes with uniform overrides drawn with a replacing Unlit material.
    let unlit_cubes = scene.cubes(UnlitMaterial::default().with_base_color(blue));
    check(
        &mut scene,
        unlit_cubes,
        unlit_material_keys::BASE_COLOR,
        replacing_unlit,
        "Unlit -> Unlit",
    );

    // Another kind: PBR cubes with uniform overrides drawn with a replacing Unlit material.
    let pbr_cubes = scene.cubes(PbrMaterial::default().with_base_color(blue));
    check(
        &mut scene,
        pbr_cubes,
        pbr_material_keys::BASE_COLOR,
        replacing_unlit,
        "Pbr -> Unlit",
    );

    // Another kind (larger layout): Unlit cubes drawn with a replacing Stylized material.
    let unlit_to_stylized = scene.cubes(UnlitMaterial::default().with_base_color(blue));
    check(
        &mut scene,
        unlit_to_stylized,
        unlit_material_keys::BASE_COLOR,
        replacing_stylized,
        "Unlit -> Stylized",
    );
}
