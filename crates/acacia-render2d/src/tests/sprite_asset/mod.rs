use super::*;
use acacia_core::Vector2;

#[test]
fn default_pixels_per_unit_matches_spec() {
    assert_eq!(DEFAULT_PIXELS_PER_UNIT, 100.0);
}

#[test]
fn texture_atlas_default_is_empty() {
    let atlas = TextureAtlas::default();
    #[cfg(feature = "render")]
    assert!(atlas.texture.is_none());
    #[cfg(feature = "render")]
    assert!(atlas.gpu_texture.is_none());
    assert!(atlas.sprites.is_empty());
    assert!(atlas.sprites_by_name.is_empty());
    assert_eq!(atlas.width, 0);
    assert_eq!(atlas.height, 0);
    assert_eq!(atlas.filter_mode, FilterMode::Linear);
    assert_eq!(atlas.alpha_mode, SpriteAlphaEncoding::Premultiplied);
    assert_eq!(atlas.key, "");
}

#[cfg(feature = "render")]
#[test]
fn texture_atlas_has_handle_typed_texture() {
    let atlas = TextureAtlas {
        texture: Some(Handle::<Texture>::new(AssetId::new())),
        ..Default::default()
    };
    assert!(atlas.texture.is_some());
}

#[test]
fn texture_atlas_sprite_lookup_by_name() {
    let mut atlas = TextureAtlas {
        key: "char".to_string(),
        ..Default::default()
    };
    atlas.sprites.push(AtlasSpriteEntry {
        name: "idle0".to_string(),
        sprite_id: AssetId::new(),
        rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        pivot: Vec2::splat(0.5),
    });
    atlas.sprites_by_name.insert("idle0".to_string(), 0);

    let entry = crate::engine::atlas_sprite(&atlas, "idle0").expect("entry by name");
    assert_eq!(entry.name, "idle0");
    assert!(crate::engine::atlas_sprite(&atlas, "missing").is_none());

    assert_eq!(atlas.sprite_names(), vec!["idle0"]);
    assert_eq!(atlas.get_by_index(0).map(|r| r.id()), Some(entry.sprite_id));
    assert_eq!(atlas.get_by_index(1), None);
    assert_eq!(atlas.get_by_name("idle0").map(|r| r.id()), Some(entry.sprite_id));
    assert_eq!(atlas.get_by_name("missing"), None);
    #[cfg(feature = "render")]
    assert_eq!(atlas.texture(), None);
}

#[cfg(feature = "render")]
#[test]
fn texture_atlas_texture_returns_typed_asset_ref() {
    let tex_id = AssetId::new();
    let atlas = TextureAtlas {
        texture: Some(Handle::<Texture>::new(tex_id)),
        ..Default::default()
    };
    assert_eq!(atlas.texture().map(|r| r.id()), Some(tex_id));
}

#[test]
fn stored_sprite_toml_round_trip() {
    let stored = StoredSprite {
        atlas: AssetId::new(),
        rect: Rect::from_min_max(Vector2::ZERO, Vector2::new(16.0, 24.0)),
        trim_rect: None,
        pivot: [0.5, 0.5],
        pixels_per_unit: 100.0,
        border: None,
        mesh: None,
        physics_shape: None,
        normal_map: None,
        color_space: TextureColorSpace::Srgb,
        premultiplied: true,
        filter: FilterMode::Nearest,
        wrap: TextureWrapMode::Clamp,
    };
    let toml = toml::to_string(&stored).expect("serialize");
    let parsed: StoredSprite = toml::from_str(&toml).expect("deserialize");
    assert_eq!(parsed.atlas, stored.atlas);
    assert_eq!(parsed.pivot, stored.pivot);
    assert_eq!(parsed.pixels_per_unit, stored.pixels_per_unit);
}

#[test]
fn stored_texture_atlas_toml_round_trip() {
    let sprite_id = AssetId::new();
    let stored = StoredTextureAtlas {
        texture: AssetId::new(),
        width: 256,
        height: 256,
        key: "char".to_string(),
        sprites: vec![StoredAtlasEntry {
            name: "frame_0".to_string(),
            sprite_id,
            rect: Rect::from_min_max(Vector2::ZERO, Vector2::new(32.0, 32.0)),
            pivot: [0.5, 0.5],
        }],
        filter_mode: FilterMode::Nearest,
        alpha_mode: SpriteAlphaEncoding::Straight,
    };
    let toml = toml::to_string(&stored).expect("serialize");
    let parsed: StoredTextureAtlas = toml::from_str(&toml).expect("deserialize");
    assert_eq!(parsed.texture, stored.texture);
    assert_eq!(parsed.key, "char");
    assert_eq!(parsed.sprites.len(), 1);
    assert_eq!(parsed.sprites[0].name, "frame_0");
    assert_eq!(parsed.sprites[0].sprite_id, sprite_id);
    assert_eq!(parsed.filter_mode, FilterMode::Nearest);
    assert_eq!(parsed.alpha_mode, SpriteAlphaEncoding::Straight);
}

#[test]
fn stored_sprite_and_atlas_require_the_canonical_shape() {
    let atlas = AssetId::new();
    let missing_pixels_per_unit = format!(
        "atlas = \"{atlas}\"\n\
         rect = {{ x = 0.0, y = 0.0, width = 16.0, height = 16.0 }}\n\
         pivot = [0.5, 0.5]\n\
         color_space = \"srgb\"\n\
         premultiplied = true\n\
         filter = \"nearest\"\n\
         wrap = \"clamp\"\n"
    );
    assert!(toml::from_str::<StoredSprite>(&missing_pixels_per_unit).is_err());

    let texture = AssetId::new();
    let unknown_atlas_field = format!(
        "texture = \"{texture}\"\n\
         width = 16\n\
         height = 16\n\
         key = \"\"\n\
         sprites = []\n\
         filter_mode = \"linear\"\n\
         alpha_mode = \"premultiplied\"\n\
         unexpected = true\n"
    );
    assert!(toml::from_str::<StoredTextureAtlas>(&unknown_atlas_field).is_err());

    let unknown_rect_field = format!(
        "atlas = \"{atlas}\"\n\
         rect = {{ x = 0.0, y = 0.0, width = 16.0, height = 16.0, unexpected = true }}\n\
         pivot = [0.5, 0.5]\n\
         pixels_per_unit = 100.0\n\
         color_space = \"srgb\"\n\
         premultiplied = true\n\
         filter = \"nearest\"\n\
         wrap = \"clamp\"\n"
    );
    assert!(toml::from_str::<StoredSprite>(&unknown_rect_field).is_err());
}
