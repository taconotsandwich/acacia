//! The play child draws the game with the player's own plugin assembly, so the
//! frame it presents into the editor's ring is the frame the built player
//! renders of the same world, byte for byte.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_core::{Asset, AssetId};
use acacia_editor_play::frame_ring::{FrameRing, FrameStorage};
use acacia_editor_play::FrameDescriptor;
use acacia_editor_play::{PlayModeBackend, PresentTarget};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_gpu::{read_texture_rgba8, GpuDevice, TextureStore};
use acacia_gpu_test_support::gpu_or_skip;
use acacia_loader::{
    GraphicsManifest, GraphicsPreference, RuntimeManifest,
    SoftwareAdapterPolicy as ManifestAdapterPolicy,
};
use acacia_node::{
    canonicalize_node_components, load_node_file_into_world, NodeComponentRegistry, NodeFile,
};
use acacia_paths::AcaciaPaths;
use acacia_render::frame_target::{FrameTarget, FrameTargetDescriptor};
use acacia_render::ScreenSize;
use acacia_render2d::{Rect2, StoredSprite, StoredTextureAtlas};
use acacia_window::{WindowState, Windows};

use super::{compiled_ui_document, one_render_at_a_time, project_manifest};

#[path = "scene_readiness.rs"]
mod scene_readiness;

pub(super) const WIDTH: u32 = 64;
pub(super) const HEIGHT: u32 = 48;
const GENERATION: u64 = 1;
/// How long either side may take to load what the world names.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(30);

const TEXTURE_ID: &str = "22222222-2222-4222-8222-222222222222";
const ATLAS_ID: &str = "33333333-3333-4333-8333-333333333333";
const SPRITE_ID: &str = "44444444-4444-4444-8444-444444444444";
const HUD_ID: &str = "55555555-5555-4555-8555-555555555555";

/// A 2x2 texture with a different colour in each texel: red, green, blue
/// and white, so the frame shows the sprite's texels where they belong.
const TEXELS: [[u8; 4]; 4] = [
    [255, 0, 0, 255],
    [0, 255, 0, 255],
    [0, 0, 255, 255],
    [255, 255, 255, 255],
];

/// One yellow panel in the top left corner, clear of the sprite.
const HUD_MARKUP: &str = r##"
        <html>
          <head>
            <style>
              #hud-panel {
                width: 16px;
                height: 8px;
                margin: 2px;
                background-color: #ffff00;
              }
            </style>
          </head>
          <body>
            <panel id="hud-panel"></panel>
          </body>
        </html>
        "##;

#[test]
fn play_child_presents_the_frame_the_built_player_renders() {
    let _guard = one_render_at_a_time();
    let world = parity_world();
    let temp = tempfile::tempdir().expect("tempdir");
    let (project, assets) = stage_project(temp.path());

    let Some(rendered) = render_in_built_player(
        &world,
        &project,
        &assets,
        &temp.path().join("data"),
        (WIDTH, HEIGHT),
        shows_the_fixture,
    ) else {
        return;
    };
    let presented = present_in_play_child(&world, &project, temp.path());

    assert_same_frame("the presented frame", &presented, &rendered);
}

/// Out of Play, a RenderFrame draws the world with the same assembly the
/// player runs for the project, so it shows the frame the player renders.
#[test]
fn render_frame_shows_the_frame_the_built_player_renders() {
    let _guard = one_render_at_a_time();
    let world = parity_world();
    let temp = tempfile::tempdir().expect("tempdir");
    let (project, assets) = stage_project(temp.path());

    let Some(rendered) = render_in_built_player(
        &world,
        &project,
        &assets,
        &temp.path().join("data"),
        (WIDTH, HEIGHT),
        shows_the_fixture,
    ) else {
        return;
    };
    let output = temp.path().join("frame.png");
    let frame = RuntimePlayBackend::new()
        .render_frame(&world, &project, WIDTH, HEIGHT, &output)
        .unwrap_or_else(|error| panic!("render the frame: {error}"));
    assert_eq!((frame.width, frame.height), (WIDTH, HEIGHT));
    let written = image::open(&output)
        .expect("open the frame")
        .to_rgba8()
        .into_raw();

    assert_same_frame("the frame RenderFrame wrote", &written, &rendered);
}

/// The parity project under `root`: its manifest, and the imports of
/// everything the world names.
pub(super) fn stage_project(root: &Path) -> (PathBuf, Vec<ImportedAsset>) {
    stage_project_with(
        root,
        &[
            "acacia-rendering",
            "acacia-rendering2d",
            "acacia-ui",
            "acacia-window",
        ],
        fixture_assets(),
    )
}

/// A project under `root` enabling `packages`, with `assets` as its imports.
pub(super) fn stage_project_with(
    root: &Path,
    packages: &[&str],
    assets: Vec<ImportedAsset>,
) -> (PathBuf, Vec<ImportedAsset>) {
    let project = root.join("project");
    std::fs::create_dir_all(&project).expect("create project");
    std::fs::write(
        project.join("acacia.toml"),
        project_manifest("player-parity", packages),
    )
    .expect("write manifest");
    publish(&project, &assets);
    (project, assets)
}

/// Fail at the first pixel `frame` differs from the built player's.
pub(super) fn assert_same_frame(side: &str, frame: &[u8], rendered: &[u8]) {
    assert_eq!(frame.len(), rendered.len(), "frame sizes differ");
    // Every frame compared is HEIGHT rows tall, whatever its width.
    let width = frame.len() / 4 / HEIGHT as usize;
    if let Some(byte) = frame.iter().zip(rendered).position(|(a, b)| a != b) {
        let pixel = byte / 4;
        panic!(
            "{side} differs from the built player's at pixel ({}, {}): {:?} != {:?}",
            pixel % width,
            pixel / width,
            &frame[pixel * 4..pixel * 4 + 4],
            &rendered[pixel * 4..pixel * 4 + 4],
        );
    }
}

/// A 2D camera, a textured sprite in the middle of its view, and a HUD
/// canvas over it.
pub(super) fn parity_world() -> NodeFile {
    toml::from_str(&parity_scene()).expect("parse world")
}

fn parity_scene() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000ba"
name = "PlayerParity"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000b1"
name = "Camera"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.Camera2D]
BackgroundR = 0.05
BackgroundG = 0.55
BackgroundB = 0.65
BackgroundA = 1.0
Zoom = 1.0
Priority = 0

[[node]]
id = "00000000-0000-0000-0000-0000000000b2"
name = "Sprite"
order = 1
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.SpriteRenderer]
Sprite = "{SPRITE_ID}"

[[node]]
id = "00000000-0000-0000-0000-0000000000b3"
name = "HUD Canvas"
order = 2
dimension = "general"

[node.components.UICanvas]
Document = "{HUD_ID}"
RenderMode = "ScreenSpaceOverlay"
ScaleMode = "ConstantPixelSize"
TargetWindow = 0
SortOrder = 0
ReferenceResolution = [{WIDTH}.0, {HEIGHT}.0]
ScreenMatchMode = "MatchWidthOrHeight"
MatchWidthOrHeight = 0.5
PixelsPerUnit = 100.0
WorldSize = [1.0, 1.0]
DepthTest = false
FaceCamera = false
"#
    )
}

/// One output an import wrote into the project's import store.
pub(super) struct ImportedAsset {
    pub(super) id: AssetId,
    pub(super) type_name: &'static str,
    pub(super) bytes: Vec<u8>,
}

/// The texture, atlas, sprite and HUD document the world names, as their
/// imports write them.
fn fixture_assets() -> Vec<ImportedAsset> {
    let id = |text: &str| text.parse::<AssetId>().expect("valid asset id");
    // ATEX v1: magic, then version, width, height, the RGBA8 format's stable
    // id (0), the mip count, and the one mip's byte length before its texels.
    let mut texture = b"ATEX".to_vec();
    for value in [1u32, 2, 2, 0, 1, 16] {
        texture.extend_from_slice(&value.to_le_bytes());
    }
    texture.extend(TEXELS.iter().flatten());
    let atlas = StoredTextureAtlas {
        texture: id(TEXTURE_ID),
        width: 2,
        height: 2,
        key: "parity".into(),
        sprites: Vec::new(),
        filter_mode: Default::default(),
        alpha_mode: Default::default(),
    };
    // 2 texels at 10 per unit is a fifth of a unit: 20 pixels on screen at
    // the camera's default 100 pixels per unit.
    let sprite = StoredSprite {
        atlas: id(ATLAS_ID),
        rect: Rect2::new(glam::Vec2::ZERO, glam::Vec2::splat(2.0)),
        trim_rect: None,
        pivot: [0.5, 0.5],
        pixels_per_unit: 10.0,
        border: None,
        mesh: None,
        physics_shape: None,
        normal_map: None,
        color_space: Default::default(),
        premultiplied: true,
        filter: Default::default(),
        wrap: Default::default(),
    };
    let encode = |value: acacia_binary::Value| acacia_binary::binary_value::encode(&value);
    vec![
        ImportedAsset {
            id: id(TEXTURE_ID),
            type_name: "acacia.image.texture",
            bytes: texture,
        },
        ImportedAsset {
            id: id(ATLAS_ID),
            type_name: acacia_render2d::TextureAtlas::TYPE_NAME,
            bytes: encode(acacia_binary::to_value(atlas).expect("encode atlas")),
        },
        ImportedAsset {
            id: id(SPRITE_ID),
            type_name: acacia_render2d::Sprite::TYPE_NAME,
            bytes: encode(acacia_binary::to_value(sprite).expect("encode sprite")),
        },
        ImportedAsset {
            id: id(HUD_ID),
            type_name: acacia_ui::CompiledUiDocument::TYPE_NAME,
            bytes: compiled_ui_document(HUD_MARKUP),
        },
    ]
}

/// Stage the assets as the project's imports, the form the play child reads
/// them in.
fn publish(project: &Path, assets: &[ImportedAsset]) {
    let target = acacia_asset::ImportTarget::editor();
    let mut write =
        acacia_asset::ProjectImportStore::begin_write(project).expect("begin project import write");
    let registry = assets
        .iter()
        .map(|asset| {
            format!(
                "[[assets]]\nid = \"{}\"\npath = \"{}\"\nkey = \"project://{}\"\ntype_name = \"{}\"\n",
                asset.id,
                source_path(asset),
                source_path(asset),
                asset.type_name
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    // TOML has no empty array of tables, so a project with no imports
    // names its empty list.
    let registry = if assets.is_empty() {
        "assets = []\n".to_string()
    } else {
        registry
    };
    *write.registry_mut() =
        acacia_asset::AssetRegistry::from_toml(&format!("schema = 2\n\n{registry}"))
            .expect("parse registry");
    let savepoint = write.begin_savepoint().expect("begin savepoint");
    let staged = assets
        .iter()
        .map(|asset| {
            let path = savepoint.output_dir().join(format!("{}.bin", asset.id));
            std::fs::write(&path, &asset.bytes).expect("stage import output");
            path
        })
        .collect::<Vec<PathBuf>>();
    let prepared = savepoint.prepare(&staged).expect("prepare import outputs");
    let objects = prepared
        .outputs()
        .map(|output| output.object_sha256().clone())
        .collect::<Vec<_>>();
    for (asset, object_sha256) in assets.iter().zip(objects) {
        write
            .manifest_mut(&target)
            .upsert(acacia_asset::ImportRecord {
                action: acacia_asset::ImportActionIdentity::new(
                    acacia_asset::ImportPrimaryInput::new(
                        asset.id,
                        acacia_asset::AssetKey::project(source_path(asset)).unwrap(),
                        acacia_asset::hash_bytes(&asset.bytes),
                    )
                    .unwrap(),
                    Vec::new(),
                    Vec::new(),
                    acacia_asset::ImporterSettings::empty(),
                    target.clone(),
                    acacia_asset::ImporterActionIdentity::new(
                        "test.parity",
                        "1",
                        "test",
                        "test-package",
                        "acacia-test-engine",
                        acacia_asset::ImporterImplementation::BuiltIn,
                    )
                    .unwrap(),
                )
                .unwrap(),
                outputs: vec![acacia_asset::ManifestOutput {
                    asset_id: asset.id,
                    subasset: None,
                    type_name: asset.type_name.to_string(),
                    object_sha256,
                    dependencies: Vec::new(),
                }],
            })
            .expect("record import");
    }
    write
        .publish_savepoint(prepared)
        .expect("publish import outputs");
    write.commit().expect("commit project import generation");
}

/// Where the asset's source would sit in the project.
pub(super) fn source_path(asset: &ImportedAsset) -> String {
    format!("assets/{}.source", asset.id)
}

/// Pack the assets the way a build does: one content group beside the
/// catalog that places each asset in it.
fn pack(data: &Path, assets: &[ImportedAsset]) {
    const GROUP_FILE: &str = "content.bin";
    let payloads = assets
        .iter()
        .map(|asset| (asset.id, asset.bytes.as_slice()))
        .collect::<Vec<_>>();
    let group =
        acacia_asset::encode_asset_group_v1(acacia_asset::AssetGroupCompressionV1::None, &payloads)
            .expect("encode content group");
    let entries = assets
        .iter()
        .zip(group.records())
        .map(|(asset, record)| acacia_loader::CatalogEntry {
            asset_id: asset.id,
            type_name: asset.type_name.to_string(),
            content_group: acacia_loader::GroupId(0),
            offset: record.offset,
            compressed_size: record.compressed_size,
            uncompressed_size: asset.bytes.len() as u32,
            dependencies: Vec::new(),
            keys: vec![format!("project://{}", source_path(asset))],
            labels: Vec::new(),
        })
        .collect::<Vec<_>>();
    let groups = [acacia_loader::GroupDescriptor {
        id: acacia_loader::GroupId(0),
        file: GROUP_FILE.to_string(),
        compression: acacia_loader::Compression::None,
        always_loaded: false,
    }];
    std::fs::write(data.join(GROUP_FILE), group.into_bytes()).expect("write content group");
    std::fs::write(
        data.join("catalog.bin"),
        acacia_loader::BinaryCatalog::encode(&entries, &groups),
    )
    .expect("write catalog");
}

/// Enter play presenting into a ring the test created, as the editor does,
/// and tick until the frame the session writes settles.
fn present_in_play_child(world: &NodeFile, project: &Path, temp: &Path) -> Vec<u8> {
    let ring_path = temp.join("game.ring");
    let ring = FrameRing::create(
        &ring_path,
        FrameDescriptor::new(GENERATION, WIDTH, HEIGHT).unwrap(),
        FrameStorage::Memory,
    )
    .expect("create ring");
    let mut backend =
        RuntimePlayBackend::new().with_user_paths(AcaciaPaths::from_root(temp.join("user")));
    backend
        .set_present(PresentTarget {
            ring_path,
            descriptor: FrameDescriptor::new(GENERATION, WIDTH, HEIGHT).unwrap(),
            scale: 1.0,
        })
        .expect("set present");
    backend
        .enter(world, project)
        .unwrap_or_else(|error| panic!("enter play: {error}"));
    let pixels = settle("the play child", shows_the_fixture, || {
        backend.step(1).expect("step");
        let frame = ring.begin_read(0).expect("the session presented a frame");
        tight_rows(frame.bytes(), ring.row_stride())
    });
    backend.exit().expect("exit play");
    pixels
}

/// Boot the player the way a packed build does, from runtime data naming the
/// project's packages and baked renderers, in a window of `size`, as the Game
/// View is, and tick until the frame it renders offscreen settles on one that
/// `shows` the world. A machine with no adapter skips the test here, before
/// either side draws.
pub(super) fn render_in_built_player(
    world: &NodeFile,
    project: &Path,
    assets: &[ImportedAsset],
    data: &Path,
    (width, height): (u32, u32),
    shows: fn(&[u8]) -> bool,
) -> Option<Vec<u8>> {
    let manifest =
        acacia_project::manifest::ProjectManifest::load(project).expect("load project manifest");
    let packages = manifest
        .resolve_engine_packages()
        .expect("resolve engine packages")
        .enabled()
        .to_vec();
    let renderers = acacia_render::config::compile_project_renderers(
        project,
        &acacia_asset::ImportTarget::editor(),
        &packages,
    )
    .expect("compile project renderers");
    std::fs::create_dir_all(data).expect("create data");
    std::fs::write(
        data.join("runtime.bin"),
        acacia_loader::binary_manifest::encode(&RuntimeManifest {
            engine_identity: acacia_engine_identity::compiled(),
            project_name: "PlayerParity".to_string(),
            startup_world: None,
            startup_node_bin: None,
            engine_packages: packages,
            project_settings: Vec::new(),
            graphics: GraphicsManifest {
                device_preference: GraphicsPreference::Auto,
                software_adapter: ManifestAdapterPolicy::Forbid,
            },
            max_save_slots: 10,
            persistence_encryption: "none".to_string(),
            persistence_integrity: "none".to_string(),
            persistence_secret_key_env: None,
            embedded_native_plugins: Vec::new(),
            native_plugins: Vec::new(),
            renderers,
        }),
    )
    .expect("write runtime manifest");
    pack(data, assets);

    let config = super::graphics_config();
    let device = gpu_or_skip(GpuDevice::new_with_config(&config))?;
    let shaders = Arc::new(
        acacia_shader::ShaderLibrary::decode(include_bytes!(env!(
            "ACACIA_EDITOR_RUNTIME_SHADER_LIBRARY_PATH"
        )))
        .expect("decode shader library"),
    );
    let world = world.clone();
    let mut app = acacia_runtime::build_app(
        acacia_runtime::AppBoot::at(data)
            .graphics(acacia_runtime::PlayerGraphics::Device { device, shaders })
            .prepare(move |app, _| {
                let (canonical, issues) = canonicalize_node_components(
                    &world,
                    &app.world.resource::<NodeComponentRegistry>(),
                );
                if !issues.is_empty() {
                    return Err(issues.join("; "));
                }
                load_node_file_into_world(&mut app.world, &canonical)
                    .map_err(|error| error.to_string())?;
                let primary = {
                    let window = app.world.resource_mut::<WindowState>();
                    window.width = width;
                    window.height = height;
                    window.clone()
                };
                app.world
                    .resource_mut::<Windows>()
                    .sync_primary_state(&primary);
                app.world.insert_resource(ScreenSize { width, height });
                let target = {
                    let gpu = app.world.resource::<GpuDevice>().clone();
                    let textures = app.world.resource_mut::<TextureStore>();
                    FrameTargetDescriptor::game_view(width, height)
                        .with_debug_readback()
                        .create(&gpu, textures)
                };
                app.world.insert_resource(target);
                Ok(())
            }),
    )
    .unwrap_or_else(|error| panic!("boot the player: {error}"));

    let pixels = settle("the built player", shows, || {
        app.update();
        let gpu = app.world.resource::<GpuDevice>().clone();
        let target = app.world.resource::<FrameTarget>();
        let textures = app.world.resource::<TextureStore>();
        let texture = textures
            .texture(target.texture)
            .expect("frame target texture");
        pollster::block_on(read_texture_rgba8(&gpu, texture, width, height))
    });
    Some(pixels)
}

/// Tick until a frame `shows` the world and the next frame is the same,
/// which it is once everything the world names has loaded.
pub(super) fn settle(
    side: &str,
    shows: fn(&[u8]) -> bool,
    mut next_frame: impl FnMut() -> Vec<u8>,
) -> Vec<u8> {
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    let mut previous = next_frame();
    loop {
        let frame = next_frame();
        if frame == previous && shows(&frame) {
            return frame;
        }
        assert!(
            Instant::now() < deadline,
            "{side} never settled on a frame showing the world; \
             the last frame's colours were {:?}",
            colour_counts(&frame)
        );
        previous = frame;
    }
}

/// The colours a frame holds, most common first, with their pixel counts.
fn colour_counts(frame: &[u8]) -> Vec<([u8; 4], usize)> {
    let mut counts = std::collections::BTreeMap::<[u8; 4], usize>::new();
    for pixel in frame.as_chunks::<4>().0 {
        *counts.entry(*pixel).or_default() += 1;
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
    counts.truncate(8);
    counts
}

/// Whether the frame carries the sprite's red and blue texels and the HUD's
/// yellow panel over the camera's clear colour.
pub(super) fn shows_the_fixture(frame: &[u8]) -> bool {
    let pixels = frame.as_chunks::<4>().0;
    let shows = |matches: fn(&[u8; 4]) -> bool| pixels.iter().any(matches);
    shows(|pixel| pixel[0] > 200 && pixel[1] < 60 && pixel[2] < 60)
        && shows(|pixel| pixel[0] < 60 && pixel[1] < 60 && pixel[2] > 200)
        && shows(|pixel| pixel[0] > 200 && pixel[1] > 200 && pixel[2] < 60)
}

fn tight_rows(bytes: &[u8], row_stride: u32) -> Vec<u8> {
    let row = (WIDTH * 4) as usize;
    bytes
        .chunks(row_stride as usize)
        .take(HEIGHT as usize)
        .flat_map(|stride| &stride[..row])
        .copied()
        .collect()
}
