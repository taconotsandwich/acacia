#[test]
fn complete_texture_settings_change_the_baked_format() {
    let asset_dir = temp_dir("platover");
    let cache_dir = temp_dir("platover-cache");
    let source = asset_dir.join("hero.png");
    write_solid_png(&source, 8, 8, [255, 255, 255, 255]);

    let desktop_registry = image_registry(ImportTarget::default());
    let ctx_desktop = execute_request_with_settings(
        &desktop_registry,
        AssetId::new(),
        RequestPaths {
            source: &source,
            output_dir: &cache_dir,
            asset_dir: &asset_dir,
            registry_path: "assets/hero.png",
        },
        ImportTarget::default(),
        texture_settings(&desktop_registry, |texture| {
            texture.insert("compression".to_string(), Value::String("none".to_string()));
        }),
    );
    let result_desktop = desktop_registry
        .execute("image", &ctx_desktop, &mut ())
        .expect("desktop");

    let mobile_target = ImportTarget::standard("android", ImportRole::Client).unwrap();
    let mobile_registry = image_registry(mobile_target.clone());
    let ctx_mobile = execute_request_with_settings(
        &mobile_registry,
        AssetId::new(),
        RequestPaths {
            source: &source,
            output_dir: &cache_dir,
            asset_dir: &asset_dir,
            registry_path: "assets/hero.png",
        },
        mobile_target,
        texture_settings(&mobile_registry, |texture| {
            texture.insert(
                "compression".to_string(),
                Value::String("astc4x4".to_string()),
            );
        }),
    );
    let result_mobile = mobile_registry
        .execute("image", &ctx_mobile, &mut ())
        .expect("mobile");

    let desktop_output = result_desktop
        .outputs
        .iter()
        .find(|output| output.subasset.is_none())
        .expect("desktop primary texture output");
    let mobile_output = result_mobile
        .outputs
        .iter()
        .find(|output| output.subasset.is_none())
        .expect("mobile primary texture output");
    let desktop_tex = fs::read(&desktop_output.output_path).expect("desktop tex");
    let mobile_tex = fs::read(&mobile_output.output_path).expect("mobile tex");
    // Pixel format identifier sits at offset 16..20 in the ATEX header.
    let desktop_format = u32::from_le_bytes(desktop_tex[16..20].try_into().expect("desktop fmt"));
    let mobile_format = u32::from_le_bytes(mobile_tex[16..20].try_into().expect("mobile fmt"));
    assert_ne!(
        desktop_format, mobile_format,
        "complete compression settings must select different texture formats"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// `.spriteatlas` packs four PNGs without overlap; assert atlas dimensions
/// and rects.
#[test]
fn spriteatlas_packs_multiple_pngs() {
    let project = temp_dir("atlas-project");
    let cache = temp_dir("atlas-cache");
    let sources = project.join("ui");
    fs::create_dir_all(&sources).expect("ui dir");
    write_solid_png(&sources.join("a.png"), 16, 16, [255, 0, 0, 255]);
    write_solid_png(&sources.join("b.png"), 16, 16, [0, 255, 0, 255]);
    write_solid_png(&sources.join("c.png"), 16, 16, [0, 0, 255, 255]);
    write_solid_png(&sources.join("d.png"), 16, 16, [255, 255, 0, 255]);

    let atlas_path = project.join("buttons.spriteatlas");
    fs::write(
        &atlas_path,
        r#"
[atlas]
max_size = 128
padding = 0
trim = false

[[atlas.sources]]
path = "ui/*.png"
"#,
    )
    .expect("atlas file");

    let asset_id = AssetId::new();
    let source_key = AssetKey::project("assets/buttons.spriteatlas").unwrap();
    let registry = crate::import_support::fixture_importer_registry(
        ImportTarget::default(),
        &["acacia-rendering2d"],
    );
    let settings = registry
        .catalog_entry_by_id("sprite-atlas")
        .expect("sprite-atlas importer in worker catalog")
        .settings_schema()
        .defaults();
    let analyze_request = acacia_asset::ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        atlas_path.to_string_lossy(),
        project.to_string_lossy(),
        settings,
        ImportTarget::default(),
        BTreeMap::from([(source_key, asset_id)]),
    )
    .unwrap();
    let ctx = materialized_execute_request(&registry, "sprite-atlas", &analyze_request, &cache);

    let result = registry
        .execute("sprite-atlas", &ctx, &mut ())
        .expect("atlas");
    let atlas_path = result
        .outputs
        .iter()
        .find(|o| o.type_name == "acacia.render2d.textureatlas")
        .expect("atlas output")
        .output_path
        .clone();
    let atlas_bytes = fs::read(&atlas_path).expect("read atlas");
    let stored: StoredTextureAtlasOutput = acacia_binary::from_value(
        acacia_binary::binary_value::decode(&atlas_bytes).expect("decode atlas AVAL"),
    )
    .expect("parse");
    assert_eq!(stored.sprites.len(), 4);
    assert!(stored.width <= 128 && stored.height <= 128);
    for (i, a) in stored.sprites.iter().enumerate() {
        for b in stored.sprites.iter().skip(i + 1) {
            assert!(
                !a.rect.intersects(&b.rect),
                "atlas rects must not overlap: {:?} vs {:?}",
                a.rect,
                b.rect
            );
        }
    }
    assert!(
        !ctx.source_inputs().is_empty(),
        "atlas action must record packed source files as inputs"
    );

    fs::remove_dir_all(&project).ok();
    fs::remove_dir_all(&cache).ok();
}

/// `SpriteAnimationClip` `.acaciadata` resolves frame URIs to AssetIds + records dependencies.
#[test]
fn sprite_animation_clip_acaciadata_resolves_frames_and_records_deps() {
    let project = temp_dir("anim-project");
    let asset_dir = project.join("assets");
    fs::create_dir_all(asset_dir.join("textures")).expect("textures dir");
    fs::create_dir_all(asset_dir.join("anims")).expect("anims dir");
    let sheet = asset_dir.join("textures/hero.png");
    write_solid_png(&sheet, 32, 16, [255, 255, 255, 255]);

    let anim_path = asset_dir.join("anims/hero_walk.acaciadata");
    fs::write(
        &anim_path,
        r#"
type = "acacia.animation2d.spriteanimationclip"
schema = "acacia.sprite_animation_clip"
repeat_count = 0
direction = "forward"

[[frames]]
sprite = "project://assets/textures/hero.png#sprite/idle0.acaciadata"
duration = 0.125

[[frames]]
sprite = "project://assets/textures/hero.png#sprite/idle1.acaciadata"
duration = 0.25
"#,
    )
    .expect("anim file");

    let registry = image_registry(ImportTarget::default());
    let settings = sprite_settings(&registry, "manual", |sprite| {
        sprite.insert(
            "frames".to_string(),
            Value::Array(vec![
                frame("idle0", "idle_0", [0, 0, 16, 16]),
                frame("idle1", "idle_1", [16, 0, 16, 16]),
            ]),
        );
    });
    let service = crate::import_support::import_service(
        &project,
        ImportTarget::default(),
        &[
            "acacia-rendering",
            "acacia-rendering2d",
            "acacia-animation2d",
        ],
    );
    service
        .configure_importer_settings(&sheet, settings)
        .expect("configure sprite settings");
    service.import_all().expect("pipeline import");

    // Find the hero sprite ids.
    let transaction = service.begin().expect("inspect animation import");
    let idle0_id = transaction
        .registry()
        .lookup_by_path("assets/textures/hero.png#sprite/idle0.acaciadata")
        .expect("idle0 entry")
        .id();
    let idle1_id = transaction
        .registry()
        .lookup_by_path("assets/textures/hero.png#sprite/idle1.acaciadata")
        .expect("idle1 entry")
        .id();

    // Animation should resolve to those ids and record them as dependencies.
    let anim_id = transaction
        .registry()
        .lookup_by_path("assets/anims/hero_walk.acaciadata")
        .expect("anim entry")
        .id();
    let manifest_output = transaction
        .manifest()
        .output(anim_id)
        .expect("animation manifest output");
    assert!(manifest_output.dependencies.contains(&idle0_id));
    assert!(manifest_output.dependencies.contains(&idle1_id));

    // Cache file content must list the same frame ids.
    let anim_path = transaction
        .output_path(anim_id)
        .expect("resolve animation output")
        .expect("animation output path");
    let anim_bytes = fs::read(anim_path).expect("read anim cache");
    let stored: StoredSpriteAnimationClipOutput = acacia_binary::from_value(
        acacia_binary::binary_value::decode(&anim_bytes).expect("decode anim AVAL"),
    )
    .expect("parse anim");
    assert_eq!(stored.frames, vec![idle0_id, idle1_id]);
    assert_eq!(stored.frame_durations, vec![0.125, 0.25]);
    assert_eq!(stored.repeat_count, 0);
    assert_eq!(stored.direction, "forward");

    fs::remove_dir_all(&project).ok();
}

/// `AnimationClip3D` `.acaciadata` bakes authored bone and morph curves into
/// the runtime `.acaciadata` cache format.
#[test]
fn animation_clip3d_acaciadata_bakes_curve_tracks() {
    let project = temp_dir("anim3d-project");
    let cache = temp_dir("anim3d-cache");
    let asset_dir = project.join("assets");
    fs::create_dir_all(asset_dir.join("anims")).expect("anims dir");

    fs::write(
        asset_dir.join("anims/move.acaciadata"),
        r#"
type = "acacia.animation3d.animationclip3d"
schema = "acacia.animation_clip_3d.v1"
duration = 1.0
sample_rate = 30.0
loop_mode = "Loop"

[[tracks]]
bone_index = 0

[tracks.translations]
interpolation = "Linear"

[[tracks.translations.keyframes]]
time = 0.0
value = [0.0, 0.0, 0.0]

[[tracks.translations.keyframes]]
time = 1.0
value = [2.0, 0.0, 0.0]

[tracks.rotations]
interpolation = "Linear"

[[tracks.rotations.keyframes]]
time = 0.0
value = [0.0, 0.0, 0.0, 1.0]

[[tracks.rotations.keyframes]]
time = 1.0
value = [0.0, 0.0, 0.7071068, 0.7071068]

[tracks.scales]
interpolation = "Step"

[[tracks.scales.keyframes]]
time = 0.0
value = [1.0, 1.0, 1.0]

[[tracks.scales.keyframes]]
time = 1.0
value = [1.25, 1.25, 1.25]

[[morph_tracks]]
target_name = "Smile"

[morph_tracks.weights]
interpolation = "Linear"

[[morph_tracks.weights.keyframes]]
time = 0.0
value = 0.0

[[morph_tracks.weights.keyframes]]
time = 1.0
value = 1.0
"#,
    )
    .expect("anim3d file");

    let service = crate::import_support::import_service(
        asset_dir
            .parent()
            .expect("asset directory has project root"),
        ImportTarget::default(),
        &["acacia-animation3d"],
    );
    service.import_all().expect("pipeline import");

    let transaction = service.begin().expect("inspect animation import");
    let animation_id = transaction
        .registry()
        .lookup_by_path("assets/anims/move.acaciadata")
        .expect("3D animation entry")
        .id();
    let animation_output = transaction
        .output_path(animation_id)
        .expect("resolve 3D animation output")
        .expect("3D animation manifest output");
    let bytes = fs::read(animation_output).expect("read animation clip");
    let clip: AnimationClip3D =
        acacia_animation3d::asset_codec::decode(&bytes).expect("decode AnimationClip3D");

    assert_eq!(clip.duration, 1.0);
    assert_eq!(clip.sample_rate, 30.0);
    assert_eq!(clip.tracks.resident().unwrap().bones.len(), 1);
    assert_eq!(clip.tracks.resident().unwrap().bones[0].bone_index, 0);
    assert_eq!(
        clip.tracks.resident().unwrap().bones[0].translations.len(),
        2
    );
    assert_eq!(
        clip.tracks.resident().unwrap().bones[0]
            .translations
            .sample(1.0)
            .x,
        2.0
    );
    assert_eq!(clip.tracks.resident().unwrap().morphs.len(), 1);
    assert_eq!(
        clip.tracks.resident().unwrap().morphs[0].target_name,
        "Smile"
    );
    assert_eq!(
        clip.tracks.resident().unwrap().morphs[0]
            .weights
            .sample(1.0),
        1.0
    );

    fs::remove_dir_all(&project).ok();
    fs::remove_dir_all(&cache).ok();
}
