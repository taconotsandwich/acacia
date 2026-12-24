//! Which loader serves the texture an atlas names, in a world that draws and
//! in one that does not.

use std::time::{Duration, Instant};

use acacia_app::{App, Plugin};
use acacia_core::{Asset, AssetState};
use acacia_image::ImagePlugin;
use acacia_loader::{AssetLoaderPlugin, DevelopmentCatalog, MemoryProvider};
use acacia_render::RenderCorePlugin;

use super::*;
use crate::SpritePlugin;

const TEXELS: [u8; 8] = [0, 0, 0, 255, 255, 255, 255, 255];

struct Authored {
    app: App,
    texture: AssetId,
    atlas: AssetId,
}

/// A world of `plugins` with an authored atlas and its 2x1 texture.
fn world_of(plugins: &[&dyn Plugin]) -> Authored {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    for plugin in plugins {
        plugin.build(&mut app);
    }

    let texture = AssetId::new();
    let atlas = AssetId::new();
    let mut atex = acacia_image::ATEX_MAGIC.to_vec();
    for value in [
        acacia_image::ATEX_VERSION,
        2,
        1,
        acacia_image::ImageFormat::Rgba8.stable_id(),
        1,
        TEXELS.len() as u32,
    ] {
        atex.extend_from_slice(&value.to_le_bytes());
    }
    atex.extend_from_slice(&TEXELS);
    let stored = StoredTextureAtlas {
        texture,
        width: 2,
        height: 1,
        key: "world".to_string(),
        sprites: Vec::new(),
        filter_mode: acacia_core::FilterMode::default(),
        alpha_mode: crate::sprite_asset::SpriteAlphaEncoding::default(),
    };
    let mut catalog = DevelopmentCatalog::new();
    catalog.register(texture, Texture::TYPE_NAME, "world.atex", Some("world.png"));
    catalog.register(
        atlas,
        TextureAtlas::TYPE_NAME,
        "world.acaciadata",
        Some("world.spriteatlas"),
    );
    let mut provider = MemoryProvider::new();
    provider.insert(texture, atex);
    provider.insert(
        atlas,
        acacia_binary::binary_value::encode(&acacia_binary::to_value(stored).unwrap()).unwrap(),
    );
    let mut server = app.world.resource_mut::<AssetServer>();
    server.add_catalog(catalog);
    server.add_provider(provider);
    Authored { app, texture, atlas }
}

impl Authored {
    fn settled<T: Asset>(&self, id: AssetId) -> Handle<T> {
        let server = self.app.world.resource::<AssetServer>();
        let handle = server.load::<T>(id);
        let deadline = Instant::now() + Duration::from_secs(5);
        while handle.state() == AssetState::Loading {
            assert!(Instant::now() < deadline, "{} timed out", T::TYPE_NAME);
            server.process_dependencies();
            std::thread::sleep(Duration::from_millis(1));
        }
        handle
    }
}

fn texels(texture: &Handle<Texture>) -> Vec<u8> {
    let texture = texture.get().expect("the texture is loaded");
    assert_eq!((texture.width(), texture.height()), (2, 1));
    acacia_image::engine::texture_data(&texture).to_vec()
}

#[test]
fn the_image_loader_serves_atlas_textures_whichever_plugin_comes_first() {
    let orders: [&[&dyn Plugin]; 4] = [
        &[&ImagePlugin, &SpritePlugin],
        &[&SpritePlugin, &ImagePlugin],
        &[&ImagePlugin, &SpritePlugin, &RenderCorePlugin],
        &[&RenderCorePlugin, &SpritePlugin, &ImagePlugin],
    ];
    for plugins in orders {
        let through_atlas = world_of(plugins);
        let atlas = through_atlas.settled::<TextureAtlas>(through_atlas.atlas);
        assert_eq!(atlas.state(), AssetState::Loaded);
        let texture = through_atlas
            .app
            .world
            .resource::<AssetServer>()
            .get_handle::<Texture>(through_atlas.texture)
            .expect("the atlas loads its texture");
        assert_eq!(texels(&texture), TEXELS);

        let by_key = world_of(plugins);
        let texture = by_key
            .app
            .world
            .resource::<AssetServer>()
            .load_key::<Texture>("world.png")
            .unwrap();
        assert_eq!(texture.id(), by_key.texture);
        assert_eq!(texels(&by_key.settled::<Texture>(by_key.texture)), TEXELS);
    }
}

#[test]
fn a_world_without_presentation_loads_the_atlas_and_a_texture_without_pixels() {
    let world = world_of(&[&SpritePlugin]);

    let atlas = world.settled::<TextureAtlas>(world.atlas);

    assert_eq!(atlas.state(), AssetState::Loaded);
    assert_eq!(atlas.get().unwrap().width, 2);
    let texture = world.settled::<Texture>(world.texture);
    assert_eq!(
        texture.state(),
        AssetState::Loaded,
        "{:?}",
        acacia_loader::engine::handle_error(&texture)
    );
    assert_eq!(texture.get().unwrap().width(), 0);
}

#[test]
fn a_world_that_draws_fails_to_load_a_texture_without_the_image_loader() {
    let orders: [&[&dyn Plugin]; 2] = [&[&SpritePlugin, &RenderCorePlugin], &[&RenderCorePlugin, &SpritePlugin]];
    for plugins in orders {
        let world = world_of(plugins);

        let atlas = world.settled::<TextureAtlas>(world.atlas);

        assert_eq!(atlas.state(), AssetState::Failed);
        let texture = world.settled::<Texture>(world.texture);
        assert!(matches!(
            acacia_loader::engine::handle_error(&texture).as_deref(),
            Some(AssetError::NoLoader(_))
        ));
    }
}
