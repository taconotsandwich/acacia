use std::sync::Arc;

use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, TextureRef};
use acacia_ecs::World;

use super::*;
use crate::{PRIMARY_WINDOW_ID, WindowCommand, WindowCommands, WindowState, Windows};

fn world(with_resolver: bool) -> World {
    let mut world = World::new();
    let state = WindowState::default();
    world.insert_resource(Windows::from_primary(state.clone()));
    world.insert_resource(state);
    world.insert_resource(WindowCommands::default());
    if with_resolver {
        let mut icons = WindowIcons::default();
        icons.enable_resolver();
        world.insert_resource(icons);
    }
    world
}

#[test]
fn window_icon_image_validates_bounds_and_byte_length() {
    let rgba: Arc<[u8]> = Arc::from([255u8; 4 * 4 * 4]);
    let img = WindowIconImage::new(rgba.clone(), 4, 4).expect("valid 4x4 RGBA8");
    assert_eq!(img.width, 4);
    assert_eq!(img.height, 4);

    assert!(WindowIconImage::new(Arc::from([]), 0, 4).is_none());
    assert!(WindowIconImage::new(Arc::from([]), 4, 0).is_none());
    assert!(WindowIconImage::new(rgba.clone(), 4, 5).is_none());
    assert!(
        WindowIconImage::new(Arc::from(vec![0u8; 4]), WindowIconImage::MAX_SIZE + 1, 1).is_none(),
        "exceeding MAX_SIZE is rejected"
    );
}

#[test]
fn set_window_icon_refuses_render_textures_and_missing_rendering_resolver() {
    let render_tex = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(1));
    let render_asset = texture_ref_from_parts(TextureRefParts::RenderTexture(AssetId::from_stable_name("render-icon")));
    let runtime_tex = texture_ref_from_parts(TextureRefParts::RuntimeTexture(2));
    let asset_tex = texture_ref_from_parts(TextureRefParts::Texture(AssetId::from_stable_name("asset-icon")));

    let mut without_rendering = world(false);
    assert!(matches!(
        set_window_icon(&mut without_rendering, PRIMARY_WINDOW_ID, render_tex),
        Err(WindowError::UnsupportedWindowIcon(_))
    ));
    assert!(matches!(
        set_window_icon(&mut without_rendering, PRIMARY_WINDOW_ID, render_asset),
        Err(WindowError::UnsupportedWindowIcon(_))
    ));
    assert_eq!(
        set_window_icon(&mut without_rendering, PRIMARY_WINDOW_ID, runtime_tex),
        Err(WindowError::RenderingUnavailable)
    );
    assert_eq!(
        set_window_icon(&mut without_rendering, PRIMARY_WINDOW_ID, asset_tex),
        Err(WindowError::RenderingUnavailable)
    );
    // Nil restores the platform default icon even without acacia-rendering.
    assert_eq!(
        set_window_icon(&mut without_rendering, PRIMARY_WINDOW_ID, TextureRef::nil()),
        Ok(())
    );
    assert_eq!(
        without_rendering.resource::<WindowCommands>().queue,
        vec![WindowCommand::SetIcon {
            id: PRIMARY_WINDOW_ID,
            icon: None,
        }]
    );
}

#[test]
fn set_window_icon_stages_pending_texture_and_nil_clears_it() {
    let mut world = world(true);
    let runtime_tex = texture_ref_from_parts(TextureRefParts::RuntimeTexture(42));

    assert_eq!(
        set_window_icon(&mut world, acacia_core::engine::window_id_from_raw(99), runtime_tex),
        Err(WindowError::UnknownWindow(acacia_core::engine::window_id_from_raw(99)))
    );

    assert_eq!(set_window_icon(&mut world, PRIMARY_WINDOW_ID, runtime_tex), Ok(()));
    assert!(world.resource::<WindowIcons>().has_pending());
    assert_eq!(
        world.resource::<WindowIcons>().pending(),
        vec![(PRIMARY_WINDOW_ID, runtime_tex)]
    );
    assert!(world.resource::<WindowCommands>().queue.is_empty());

    assert_eq!(
        set_window_icon(&mut world, PRIMARY_WINDOW_ID, TextureRef::nil()),
        Ok(())
    );
    assert!(!world.resource::<WindowIcons>().has_pending());
    assert_eq!(
        world.resource::<WindowIcons>().texture(PRIMARY_WINDOW_ID),
        TextureRef::nil()
    );
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        vec![WindowCommand::SetIcon {
            id: PRIMARY_WINDOW_ID,
            icon: None,
        }]
    );
}
