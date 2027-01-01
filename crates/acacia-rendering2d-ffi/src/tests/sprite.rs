use acacia_core::{AssetId, FilterMode, Rect, TextureColorSpace, TextureWrapMode};
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_loader::Handle;
use acacia_loader::handle::UntypedHandle;
use acacia_render2d::engine::{SpriteData, TextureAtlasData, sprite_from_data, texture_atlas_from_data};
use acacia_render2d::sprite_asset::{AtlasSpriteEntry, SpriteAlphaEncoding};
use acacia_render2d::{PivotMode, SpriteRenderer};
use acacia_scripting_core::assets::{alloc_asset_handle, release_asset_handle};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::types::FfiVec2;
use acacia_scripting_core::{FfiEntity, StatusCode};
use glam::{Vec2, Vec4};

use super::*;
use crate::sprite_renderer::{acacia_sprite_renderer_get_pivot_mode, acacia_sprite_renderer_set_pivot_mode};

fn loaded_handle<T: acacia_core::Asset>(asset: T) -> u64 {
    let handle = Handle::<T>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, asset);
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}

#[test]
fn texture_atlas_and_sprite_metadata_cross_the_boundary() {
    let atlas_id = AssetId::new();
    let sprite_id = AssetId::new();
    let atlas = texture_atlas_from_data(TextureAtlasData {
        key: "sheet".to_string(),
        texture: None,
        gpu_texture: None,
        source_texture: AssetId::NIL,
        sprites: vec![AtlasSpriteEntry {
            name: "hero".to_string(),
            sprite_id,
            rect: Rect::new(4.0, 8.0, 32.0, 48.0),
            pivot: Vec2::new(0.25, 0.75),
        }],
        sprites_by_name: std::iter::once(("hero".to_string(), 0)).collect(),
        width: 512,
        height: 256,
        filter_mode: FilterMode::Nearest,
        alpha_mode: SpriteAlphaEncoding::Premultiplied,
    });
    let atlas_handle = loaded_handle(atlas);

    assert_eq!(acacia_texture_atlas_width(atlas_handle), 512);
    assert_eq!(acacia_texture_atlas_height(atlas_handle), 256);
    let mut filter = 99u8;
    assert_eq!(
        acacia_texture_atlas_filter_mode(atlas_handle, Out::from(&mut filter)),
        StatusCode::Ok
    );
    assert_eq!(filter, FilterMode::Nearest as u8);
    assert_eq!(acacia_texture_atlas_width(0), -1);
    assert_eq!(acacia_texture_atlas_height(0), -1);
    assert_eq!(
        acacia_texture_atlas_filter_mode(atlas_handle, Out::null()),
        StatusCode::InvalidArgument
    );

    let full_sprite = sprite_from_data(SpriteData {
        atlas: Handle::new(atlas_id),
        rect: Rect::new(4.0, 8.0, 32.0, 48.0),
        trim_rect: Some(Rect::new(6.0, 10.0, 28.0, 40.0)),
        pivot: Vec2::new(0.25, 0.75),
        pixels_per_unit: 64.0,
        border: Some(Vec4::new(1.0, 2.0, 3.0, 4.0)),
        mesh: None,
        physics_shape: None,
        normal_map: None,
        color_space: TextureColorSpace::Srgb,
        premultiplied: false,
        filter: FilterMode::Linear,
        wrap: TextureWrapMode::Mirror,
    });
    let full_handle = loaded_handle(full_sprite);

    let (mut x, mut y, mut w, mut h) = (0.0, 0.0, 0.0, 0.0);
    assert_eq!(
        acacia_sprite_rect(
            full_handle,
            Out::from(&mut x),
            Out::from(&mut y),
            Out::from(&mut w),
            Out::from(&mut h)
        ),
        StatusCode::Ok
    );
    assert_eq!((x, y, w, h), (4.0, 8.0, 32.0, 48.0));

    let mut has = 0u8;
    assert_eq!(
        acacia_sprite_trim_rect(
            full_handle,
            Out::from(&mut has),
            Out::from(&mut x),
            Out::from(&mut y),
            Out::from(&mut w),
            Out::from(&mut h)
        ),
        StatusCode::Ok
    );
    assert_eq!(has, 1);
    assert_eq!((x, y, w, h), (6.0, 10.0, 28.0, 40.0));

    let mut pivot = FfiVec2 { x: 0.0, y: 0.0 };
    assert_eq!(acacia_sprite_pivot(full_handle, Out::from(&mut pivot)), StatusCode::Ok);
    assert_eq!((pivot.x, pivot.y), (0.25, 0.75));

    let (mut bl, mut bb, mut br, mut bt) = (0.0, 0.0, 0.0, 0.0);
    assert_eq!(
        acacia_sprite_border(
            full_handle,
            Out::from(&mut has),
            Out::from(&mut bl),
            Out::from(&mut bb),
            Out::from(&mut br),
            Out::from(&mut bt)
        ),
        StatusCode::Ok
    );
    assert_eq!(has, 1);
    assert_eq!((bl, bb, br, bt), (1.0, 2.0, 3.0, 4.0));

    let mut premul = 99u8;
    assert_eq!(
        acacia_sprite_premultiplied(full_handle, Out::from(&mut premul)),
        StatusCode::Ok
    );
    assert_eq!(premul, 0);

    let mut sprite_filter = 99u8;
    assert_eq!(
        acacia_sprite_filter(full_handle, Out::from(&mut sprite_filter)),
        StatusCode::Ok
    );
    assert_eq!(sprite_filter, FilterMode::Linear as u8);

    let mut wrap = 99u8;
    assert_eq!(acacia_sprite_wrap(full_handle, Out::from(&mut wrap)), StatusCode::Ok);
    assert_eq!(wrap, TextureWrapMode::Mirror as u8);

    let minimal = acacia_render2d::engine::sprite_from_atlas(
        Handle::new(atlas_id),
        Rect::new(0.0, 0.0, 16.0, 16.0),
        Vec2::splat(0.5),
        100.0,
    );
    let minimal_handle = loaded_handle(minimal);
    assert_eq!(
        acacia_sprite_trim_rect(
            minimal_handle,
            Out::from(&mut has),
            Out::from(&mut x),
            Out::from(&mut y),
            Out::from(&mut w),
            Out::from(&mut h)
        ),
        StatusCode::Ok
    );
    assert_eq!(has, 0);
    assert_eq!(
        acacia_sprite_border(
            minimal_handle,
            Out::from(&mut has),
            Out::from(&mut bl),
            Out::from(&mut bb),
            Out::from(&mut br),
            Out::from(&mut bt)
        ),
        StatusCode::Ok
    );
    assert_eq!(has, 0);
    assert_eq!(
        acacia_sprite_pivot(0, Out::from(&mut pivot)),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_sprite_pivot(minimal_handle, Out::null()),
        StatusCode::InvalidArgument
    );

    let _ = release_asset_handle(atlas_handle);
    let _ = release_asset_handle(full_handle);
    let _ = release_asset_handle(minimal_handle);
}

#[test]
fn sprite_renderer_pivot_mode_round_trips_and_respects_deferred_overlay() {
    let mut world = World::new();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_render2d::engine::sprite_renderer_from_handle(Handle::new(AssetId::new())),
    );
    let ffi_entity = FfiEntity::from(entity);

    let mut is_override = 99u8;
    let mut pivot = FfiVec2 { x: 9.0, y: 9.0 };
    let custom = FfiVec2 { x: 0.2, y: 0.8 };
    let bad = FfiVec2 { x: f32::NAN, y: 0.5 };

    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_sprite_renderer_get_pivot_mode(ffi_entity, Out::from(&mut is_override), Out::from(&mut pivot)),
            StatusCode::Ok
        );
        assert_eq!(is_override, 0);

        assert_eq!(
            acacia_sprite_renderer_set_pivot_mode(ffi_entity, 1, Some(&custom)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_renderer_get_pivot_mode(ffi_entity, Out::from(&mut is_override), Out::from(&mut pivot)),
            StatusCode::Ok
        );
        assert_eq!(is_override, 1);
        assert_eq!((pivot.x, pivot.y), (0.2, 0.8));

        assert_eq!(
            acacia_sprite_renderer_set_pivot_mode(ffi_entity, 1, Some(&bad)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_sprite_renderer_set_pivot_mode(ffi_entity, 1, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_sprite_renderer_set_pivot_mode(ffi_entity, 2, Some(&custom)),
            StatusCode::InvalidArgument
        );
    });

    enter_world(&mut world, |_| {
        enter_deferred();
        begin_script_overlay();
        assert_eq!(
            acacia_sprite_renderer_set_pivot_mode(ffi_entity, 0, None),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_renderer_get_pivot_mode(ffi_entity, Out::from(&mut is_override), Out::from(&mut pivot)),
            StatusCode::Ok
        );
        assert_eq!(is_override, 0);
        end_script_overlay();
        exit_deferred();
    });
    flush_core_commands(&mut world);
    assert_eq!(
        world.get_component::<SpriteRenderer>(entity).unwrap().pivot_mode(),
        PivotMode::Asset
    );
}
