use acacia_core::Vector2;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_test_support::world_view::node_2d;
use acacia_node::{NodeData, NodeFile};
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::first_frame::publish_green_sprite;
use acacia_rendering_editor::viewport::test_support::moves::assert_an_edit_draws_as_a_reload;
use acacia_rendering_editor::viewport::test_support::scene_view2d::capture_scene;
use acacia_rendering_editor::viewport::test_support::scene_view2d::far_camera2d_and_sprite_world;
use acacia_rendering_editor::viewport::test_support::scene_view2d::no_post_scene;
use acacia_rendering_editor::viewport::test_support::scene_view2d::scene_pixel;
use acacia_rendering_editor::viewport::test_support::scene_view2d::square_and_background;
use acacia_rendering_editor::viewport::test_support::scene_view2d::write_manifest;
use uuid::Uuid;

#[test]
fn a_2d_only_project_without_post_keeps_its_background_as_its_sprite_colour() {
    crate::initialize_editor_registry();
    let Some((square, background)) = square_and_background(&["acacia-rendering2d"]) else {
        return;
    };
    assert_eq!(
        square,
        [0, 255, 0, 255],
        "the scene sprite must match the player colour"
    );
    assert_eq!(
        background, square,
        "a project without post must show the same authored colour in its background and sprite"
    );
}

#[test]
fn a_no_post_scene_view_keeps_authored_renderer_flags_in_either_setup_order() {
    crate::initialize_editor_registry();
    use acacia_render::config::{AcaciaRenderFeatureConfig, AcaciaRendererConfig};
    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), &["acacia-rendering2d"]);
    let config = AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer2d".into()),
        rendering_path: None,
        settings: acacia_binary::Table::from([("isometric_angle".to_owned(), acacia_binary::Value::Float(30.0))]),
        features: vec![AcaciaRenderFeatureConfig {
            id: "acacia::sprites".into(),
            enabled: false,
            settings: acacia_binary::Table::new(),
            event: None,
            order: None,
        }],
        drawn_pass_tags: Vec::new(),
    };
    let id = acacia_core::AssetId::from_stable_name("no-post-2d-renderer");
    let manifest = acacia_loader::RendererManifest {
        renderers: vec![acacia_loader::BakedRenderer {
            id,
            pipeline: config.to_binary().unwrap(),
        }],
        defaults: vec![id],
        quality_levels: Vec::new(),
    };
    for config_first in [false, true] {
        let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
        if config_first {
            renderer.apply_authored_renderer(&manifest).unwrap();
        }
        renderer.set_project_root(project.path().to_path_buf());
        if !config_first {
            renderer.apply_authored_renderer(&manifest).unwrap();
        }
        let renderers = renderer.app.world.resource::<acacia_render::CameraRenderers>();
        let pipeline = renderers
            .kind_renderer(acacia_render::CameraSourceKind::Camera2D)
            .unwrap();
        let sprites = pipeline
            .feature_info()
            .into_iter()
            .find(|entry| entry.id == "acacia::sprites")
            .unwrap();
        assert!(!sprites.enabled, "the direct kind must retain authored participation");
    }
}

#[test]
fn changed_2d_renderer_defaults_reach_a_running_editor_viewport() {
    crate::initialize_editor_registry();
    use acacia_binary::{Table, Value};
    use acacia_core::AssetId;
    use acacia_loader::{BakedRenderer, RendererManifest};
    use acacia_render::config::AcaciaRendererConfig;
    use acacia_render2d::engine::PixelPerfectDefaults;
    use acacia_render2d::{PixelSnapMode, PixelUpscaleFilter, PixelsPerUnit};

    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), &["acacia-rendering2d"]);
    let make_manifest = |ppu: f64, snap: i64, filter: i64| {
        let id = AssetId::from_stable_name("editor-2d-defaults-renderer");
        let config = AcaciaRendererConfig {
            asset_type: Some("acacia.render.renderer2d".into()),
            rendering_path: None,
            settings: Table::from([
                ("pixels_per_unit".to_owned(), Value::Float(ppu)),
                ("pixel_snap_mode".to_owned(), Value::Integer(snap)),
                ("upscale_filter".to_owned(), Value::Integer(filter)),
            ]),
            features: Vec::new(),
            drawn_pass_tags: Vec::new(),
        };
        RendererManifest {
            renderers: vec![BakedRenderer {
                id,
                pipeline: config.to_binary().unwrap(),
            }],
            defaults: vec![id],
            quality_levels: Vec::new(),
        }
    };

    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    renderer.set_project_root(project.path().to_path_buf());
    renderer
        .apply_authored_renderer(&make_manifest(16.0, 2, 1))
        .expect("initial 2D renderer applies to the editor viewport");

    assert_eq!(renderer.app.world.resource::<PixelsPerUnit>().value(), 16.0);
    assert_eq!(
        *renderer.app.world.resource::<PixelPerfectDefaults>(),
        PixelPerfectDefaults {
            pixel_snap_mode: PixelSnapMode::Vertex,
            upscale_filter: PixelUpscaleFilter::SharpBilinear,
        }
    );

    // Re-applying a changed project 2D renderer updates all three defaults on the running viewport.
    renderer
        .apply_authored_renderer(&make_manifest(32.0, 1, 2))
        .expect("updated 2D renderer applies to the running editor viewport");

    assert_eq!(renderer.app.world.resource::<PixelsPerUnit>().value(), 32.0);
    assert_eq!(
        *renderer.app.world.resource::<PixelPerfectDefaults>(),
        PixelPerfectDefaults {
            pixel_snap_mode: PixelSnapMode::Transform,
            upscale_filter: PixelUpscaleFilter::Linear,
        }
    );
}

#[test]
fn a_no_post_scene_view_draws_world_debug_overlays() {
    crate::initialize_editor_registry();
    let Some((_project, mut renderer, _)) = no_post_scene() else {
        return;
    };
    renderer
        .app
        .add_exclusive_system_to_set(acacia_ecs::Phase::PreRender, "Test2DOverlay", |world| {
            let mut gizmos = world.resource_mut::<acacia_gizmos::Gizmos2D>();
            let mut overlay = gizmos.with_depth_mode(acacia_gizmos::GizmoDepthMode::Overlay);
            overlay.triangle(
                Vector2::new(-0.2, -0.2),
                Vector2::new(-0.1, -0.2),
                Vector2::new(-0.15, -0.1),
                acacia_core::Color::new(1.0, 1.0, 0.0, 1.0),
            );
        });
    renderer.app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "Test2DOverlay",
        acacia_gizmos::COLLECT_GIZMOS_SET,
    );
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    assert_eq!(
        scene_pixel(&pixels, 17, 47),
        [255, 255, 0, 255],
        "the direct scene view must retain debug overlays"
    );
}

#[test]
fn a_2d_view_draws_extension_gizmos_over_sprites() {
    crate::initialize_editor_registry();
    let Some((project, mut renderer, _)) = no_post_scene() else {
        return;
    };
    let yellow = [1.0, 1.0, 0.0, 1.0];
    let is_yellow = |px: [u8; 4]| px[0] > 200 && px[1] > 200 && px[2] < 50;
    // Sprite spans x 40..56, y 8..24 (world x 0.08..0.24, y 0.08..0.24).
    renderer.set_extension_gizmos(vec![acacia_editor_protocol::viewport::GizmoShape::Line {
        from: [0.08, 0.16, 0.0],
        to: [0.24, 0.16, 0.0],
        color: yellow,
    }]);

    let direct_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let direct_px = scene_pixel(&direct_pixels, 48, 16);
    assert!(
        is_yellow(direct_px),
        "direct 2D-only project must draw extension gizmo over sprite at (48, 16), got {direct_px:?}"
    );

    write_manifest(project.path(), &["acacia-rendering2d", "acacia-rendering3d"]);
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    let mixed_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let mixed_px = scene_pixel(&mixed_pixels, 48, 16);
    assert!(
        is_yellow(mixed_px),
        "mixed 2D+3D project in 2D view must draw extension gizmo over sprite at (48, 16), got {mixed_px:?}"
    );
}

#[test]
fn a_2d_view_draws_gizmo_labels_over_sprites() {
    crate::initialize_editor_registry();
    let Some((project, mut renderer, _)) = no_post_scene() else {
        return;
    };
    let yellow = [1.0, 1.0, 0.0, 1.0];
    let count_yellow = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 120 && px[1] > 180 && px[2] < 80)
            .count()
    };
    // Sprite spans x 40..56, y 8..24 (world x 0.08..0.24, y 0.08..0.24).
    renderer.set_extension_gizmos(vec![acacia_editor_protocol::viewport::GizmoShape::Label {
        position: [0.16, 0.16, 0.0],
        text: "HI".into(),
        color: yellow,
        size_px: None,
    }]);

    let direct_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let direct_yellow = count_yellow(&direct_pixels);
    assert!(
        direct_yellow > 10,
        "direct 2D-only project must draw gizmo label over sprite (got {direct_yellow} yellow pixels)"
    );

    write_manifest(project.path(), &["acacia-rendering2d", "acacia-rendering3d"]);
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    let mixed_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let mixed_yellow = count_yellow(&mixed_pixels);
    assert!(
        mixed_yellow > 10,
        "mixed 2D+3D project in 2D view must draw gizmo label over sprite (got {mixed_yellow} yellow pixels)"
    );
}

#[test]
fn a_2d_view_draws_runtime_gizmo_labels_over_sprites() {
    crate::initialize_editor_registry();
    let Some((_project, mut renderer, _)) = no_post_scene() else {
        return;
    };
    renderer
        .app
        .add_exclusive_system_to_set(acacia_ecs::Phase::PreRender, "Test2DLabelOverlay", |world| {
            let mut gizmos = world.resource_mut::<acacia_gizmos::Gizmos2D>();
            gizmos.label(
                Vector2::new(0.16, 0.16),
                "HI",
                acacia_core::Color::new(1.0, 1.0, 0.0, 1.0),
                14.0,
            );
        });
    renderer.app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "Test2DLabelOverlay",
        acacia_gizmos::COLLECT_GIZMOS_SET,
    );

    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let yellow = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] > 120 && px[1] > 180 && px[2] < 80)
        .count();
    assert!(
        yellow > 10,
        "2D view must draw runtime Gizmos2D labels over sprite (got {yellow} yellow pixels)"
    );
}

#[test]
fn a_2d_view_draws_non_overlay_tool_shapes_over_sprites() {
    crate::initialize_editor_registry();
    let Some((project, mut renderer, _)) = no_post_scene() else {
        return;
    };
    let yellow = [1.0, 1.0, 0.0, 1.0];
    let is_yellow = |px: [u8; 4]| px[0] > 200 && px[1] > 200 && px[2] < 50;
    // Sprite spans x 40..56, y 8..24 (world x 0.08..0.24, y 0.08..0.24).
    renderer.set_tool_shapes(vec![acacia_editor_protocol::viewport::ToolShape::Line {
        from: [0.08, 0.16, 0.0],
        to: [0.24, 0.16, 0.0],
        color: yellow,
        depth_mode: acacia_editor_protocol::viewport::GizmoDepthMode::DepthTested,
    }]);

    let direct_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let direct_px = scene_pixel(&direct_pixels, 48, 16);
    assert!(
        is_yellow(direct_px),
        "direct 2D-only project must draw non-overlay tool shape over sprite at (48, 16), got {direct_px:?}"
    );

    write_manifest(project.path(), &["acacia-rendering2d", "acacia-rendering3d"]);
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    let mixed_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let mixed_px = scene_pixel(&mixed_pixels, 48, 16);
    assert!(
        is_yellow(mixed_px),
        "mixed 2D+3D project in 2D view must draw non-overlay tool shape over sprite at (48, 16), got {mixed_px:?}"
    );
}

#[test]
fn a_2d_only_scene_view_draws_sprite_with_custom_material() {
    use acacia_asset::{CompiledShaderLibrary, ImportTarget, ProjectImportStore};
    use acacia_core::{AssetId, AssetRef, CompareFunction, ShaderBackend};
    use acacia_render::material::{
        MaterialBlendMode, MaterialCullMode, MaterialInstance, MaterialPass, MaterialPassTag, MaterialProperty,
        MaterialPropertyKind, MaterialShader,
    };
    use acacia_rendering_editor::viewport::test_support::import_catalog::publish;
    use acacia_rhi::{BackendId, ShaderStages};
    use acacia_shader::{MaterialInputType, MaterialInputs, Shader};
    use acacia_shader_aot::{ProjectShaderSource, build_player_shader_library};

    const RECOLOR_SPRITE_WGSL: &str = r#"
#import "@acacia/render2d/sprite_material.wgsl"

@vertex
fn vs_sprite(input: AcaciaSpriteVertexInput) -> AcaciaSpriteVertexOutput {
    return acacia_sprite_vertex(input);
}

@fragment
fn fs_sprite(input: AcaciaSpriteVertexOutput) -> @location(0) vec4<f32> {
    let texel = acacia_sprite_sample_straight(input, input.uv);
    return acacia_sprite_output(input, vec4<f32>(material.color.rgb, texel.a * material.color.a));
}
"#;

    crate::initialize_editor_registry();
    let Some((project, mut renderer, mut world)) = no_post_scene() else {
        return;
    };
    let backend = match renderer.app.world.resource::<acacia_gpu::GpuDevice>().backend().id {
        BackendId::WGPU => ShaderBackend::Wgpu,
        BackendId::METAL => ShaderBackend::Metal,
        BackendId::VULKAN => ShaderBackend::Ash,
        other => panic!("unsupported backend {other:?}"),
    };
    let sources = [ProjectShaderSource {
        surface: None,
        library_key: "project://recolor_sprite".to_string(),
        virtual_path: "assets/shaders/recolor_sprite.wgsl".to_string(),
        source: MaterialInputs::new(2, false, [("color", MaterialInputType::Vec4)], [])
            .unwrap()
            .declare_after(RECOLOR_SPRITE_WGSL),
    }];
    let (library, built) = build_player_shader_library(&[], &sources, &[], &[backend], None, &|| false)
        .expect("compile custom 2D sprite material shader");
    let wgsl_asset = built[0].asset.clone().expect("compiled sprite shader asset");
    let library_bytes = library.encode().expect("encode project shader library");

    let (wgsl_id, shader_id, material_id) = (AssetId::new(), AssetId::new(), AssetId::new());
    publish::<Shader>(
        project.path(),
        wgsl_id,
        &acacia_shader::engine::encode_shader(&wgsl_asset).unwrap(),
    );
    let material_shader = MaterialShader {
        schema: acacia_render::material::MATERIAL_SHADER_SCHEMA,
        shader: AssetRef::new(wgsl_id),
        abi_digest: [1; 32],
        interface_digest: [2; 32],
        descriptor_digest: [3; 32],
        uniform_size: 16,
        uniform_visibility: ShaderStages::FRAGMENT,
        properties: vec![MaterialProperty::uniform(
            "color",
            MaterialPropertyKind::Color,
            0,
            MaterialPropertyKind::Color.default_value(),
        )],
        samplers: Vec::new(),
        render: acacia_render::material::MaterialShaderRender::Passes {
            passes: vec![MaterialPass {
                name: "sprite".to_string(),
                tag: MaterialPassTag::new("sprite"),
                vertex_entry: "vs_sprite".to_string(),
                fragment_entry: Some("fs_sprite".to_string()),
                cull: MaterialCullMode::None,
                front_face: Default::default(),
                depth_compare: CompareFunction::LessEqual,
                depth_write: false,
                blend: MaterialBlendMode::Alpha,
            }],
        },
    };
    publish::<MaterialShader>(
        project.path(),
        shader_id,
        &acacia_binary::binary_value::encode(&acacia_binary::to_value(&material_shader).unwrap()).unwrap(),
    );
    let material_instance = acacia_binary::Value::Table(acacia_binary::Table::from([
        (
            "shader".to_string(),
            acacia_binary::to_value(AssetRef::<MaterialShader>::new(shader_id)).unwrap(),
        ),
        (
            "shader_descriptor_digest".to_string(),
            acacia_binary::to_value(material_shader.descriptor_digest).unwrap(),
        ),
        ("value_digest".to_string(), acacia_binary::to_value([7u8; 32]).unwrap()),
        (
            "uniform_words".to_string(),
            acacia_binary::to_value(vec![
                1.0f32.to_bits(),
                0.0f32.to_bits(),
                0.0f32.to_bits(),
                1.0f32.to_bits(),
            ])
            .unwrap(),
        ),
        ("textures".to_string(), acacia_binary::Value::Array(Vec::new())),
    ]));
    publish::<MaterialInstance>(
        project.path(),
        material_id,
        &acacia_binary::binary_value::encode(&material_instance).unwrap(),
    );
    {
        let target = ImportTarget::editor();
        let mut write = ProjectImportStore::begin_write(project.path()).unwrap();
        let savepoint = write.begin_savepoint().unwrap();
        let staged = savepoint.output_dir().join("shaders.acsl");
        std::fs::write(&staged, &library_bytes).unwrap();
        let prepared = savepoint.prepare(std::slice::from_ref(&staged)).unwrap();
        let object_sha256 = prepared.outputs().next().unwrap().object_sha256().clone();
        write.publish_savepoint(prepared).unwrap();
        write
            .manifest_mut(&target)
            .set_compiled_outputs(
                Vec::new(),
                Some(CompiledShaderLibrary {
                    object_sha256,
                    backends: vec![backend.name().to_string()],
                    compilation_stamp: acacia_asset::hash_bytes(&library_bytes),
                }),
            )
            .unwrap();
        write.commit().unwrap();
    }

    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    let sprite_renderer = world
        .nodes
        .iter_mut()
        .find_map(|node| node.components.get_mut("SpriteRenderer"))
        .and_then(|value| match value {
            acacia_binary::Value::Table(table) => Some(table),
            _ => None,
        })
        .expect("scene must carry a SpriteRenderer table");
    sprite_renderer.insert("Material".into(), acacia_binary::Value::String(material_id.to_string()));
    renderer.reload_world(&world).unwrap();

    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let sprite_px = scene_pixel(&pixels, 48, 16);
    assert!(
        sprite_px[0] > 200 && sprite_px[1] < 40 && sprite_px[2] < 40 && sprite_px[3] == 255,
        "2D-only World View must draw SpriteRenderer.Material in authored red over green sprite, got {sprite_px:?}"
    );
    assert_eq!(
        scene_pixel(&pixels, 8, 56),
        [0, 0, 255, 255],
        "2D-only World View background outside the sprite must stay blue"
    );
}

/// A project with a one-unit green square, a view that draws it, and a world
/// of a camera, a parent and a square below it.
fn square_scene() -> (tempfile::TempDir, NodeFile) {
    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), &["acacia-rendering2d"]);
    let mut world = far_camera2d_and_sprite_world(publish_green_sprite(project.path()));
    let parent = node_2d(Uuid::new_v4(), [0.0, 0.0]);
    world.nodes[1].parent = Some(parent.id);
    world.nodes.push(parent);
    for node in &mut world.nodes {
        node.transform_2d.as_mut().unwrap().position = [0.0, 0.0];
    }
    (project, world)
}

fn assert_square_scene_move(surface: ViewportSurfaceKind, node: usize, position: [f32; 2]) {
    assert_square_scene_edit(surface, node, |node| {
        node.transform_2d.as_mut().unwrap().position = position;
    });
}

fn assert_square_scene_edit(surface: ViewportSurfaceKind, node: usize, edit: impl FnOnce(&mut NodeData)) {
    crate::initialize_editor_registry();
    let (project, before) = square_scene();
    let mut edited = before.clone();
    edit(&mut edited.nodes[node]);
    let view = || {
        let mut view = ViewportRenderer::new(64, 64);
        acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut view, project.path()).unwrap();
        view.set_view_mode(ViewportViewMode::D2);
        view
    };
    assert_an_edit_draws_as_a_reload(view, &before, &edited, surface, |_| {});
}

#[test]
fn a_moved_sprite_draws_as_a_reload_of_its_world_does() {
    assert_square_scene_move(ViewportSurfaceKind::EditorWorld, 1, [0.3, 0.2]);
    assert_square_scene_move(ViewportSurfaceKind::RuntimeGameView, 1, [0.5, 0.4]);
}

#[test]
fn a_sprite_under_a_moved_parent_draws_as_a_reload_of_its_world_does() {
    assert_square_scene_move(ViewportSurfaceKind::EditorWorld, 2, [0.3, 0.2]);
}

#[test]
fn a_moved_2d_camera_draws_as_a_reload_of_its_world_does() {
    assert_square_scene_move(ViewportSurfaceKind::RuntimeGameView, 0, [0.5, 0.3]);
}

#[test]
fn an_edited_sprite_draws_as_a_reload_of_its_world_does() {
    fn fields(node: &mut NodeData) -> &mut acacia_binary::Table {
        node.components
            .get_mut("SpriteRenderer")
            .unwrap()
            .as_table_mut()
            .unwrap()
    }
    for surface in [ViewportSurfaceKind::EditorWorld, ViewportSurfaceKind::RuntimeGameView] {
        assert_square_scene_edit(surface, 1, |node| {
            fields(node).insert("ColorG".into(), acacia_binary::Value::Float(0.25));
        });
        assert_square_scene_edit(surface, 1, |node| {
            fields(node).insert("PivotX".into(), acacia_binary::Value::Float(0.0));
            fields(node).insert("UseAssetPivot".into(), acacia_binary::Value::Boolean(false));
        });
        assert_square_scene_edit(surface, 1, |node| {
            fields(node).insert("Visible".into(), acacia_binary::Value::Boolean(false));
        });
        assert_square_scene_edit(surface, 1, |node| {
            acacia_node::set_component_table_enabled(fields(node), false);
        });
    }
}
