use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, TextureRef};
use acacia_ecs::World;
use acacia_gpu::{RuntimeRenderTextureRegistry, RuntimeTextureRegistry, TextureFormat};
use acacia_loader::AssetServer;
use acacia_rhi::GraphicsLimits;

use super::*;

fn key(id: u128) -> CookieKey {
    let hex = format!("{id:032x}");
    let formatted = format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    );
    let asset: AssetId = formatted.parse().unwrap();
    CookieKey::Cookie(texture_ref_from_parts(TextureRefParts::Texture(asset)))
}

#[test]
fn cookie_larger_than_max_slot_is_scaled_down_preserving_aspect() {
    assert_eq!(clamped_cookie_extent(128, 64, LIGHT_COOKIE_MAX_SLOT_SIZE), (128, 64));
    assert_eq!(
        clamped_cookie_extent(2048, 1024, LIGHT_COOKIE_MAX_SLOT_SIZE),
        (LIGHT_COOKIE_MAX_SLOT_SIZE, LIGHT_COOKIE_MAX_SLOT_SIZE / 2)
    );
    assert_eq!(
        clamped_cookie_extent(1024, 4096, LIGHT_COOKIE_MAX_SLOT_SIZE),
        (LIGHT_COOKIE_MAX_SLOT_SIZE / 4, LIGHT_COOKIE_MAX_SLOT_SIZE)
    );
    assert_eq!(LIGHT_COOKIE_ATLAS_SIZE, 2048);
}

#[test]
fn packer_reuses_unchanged_slots_and_recopies_only_when_stamp_changes() {
    let mut packer = CookieAtlasPacker::new(256, 128);
    let k = key(1);

    packer.begin_frame();
    let first = packer.place(k, 64, 64, CookieStamp::Manual(1)).unwrap();
    assert!(first.needs_copy);
    assert!(!first.repacked);

    // Idle frame: same stamp -> no copy needed.
    packer.begin_frame();
    assert_eq!(
        packer.touch_if_unchanged(k, &CookieStamp::Manual(1)),
        Some(first.uv_rect)
    );
    let idle = packer.place(k, 64, 64, CookieStamp::Manual(1)).unwrap();
    assert!(!idle.needs_copy);
    assert_eq!(idle.rect, first.rect);

    // Changed frame: new stamp -> re-copies into the same slot.
    packer.begin_frame();
    assert_eq!(packer.touch_if_unchanged(k, &CookieStamp::Manual(2)), None);
    let changed = packer.place(k, 64, 64, CookieStamp::Manual(2)).unwrap();
    assert!(changed.needs_copy);
    assert_eq!(changed.rect, first.rect);
}

#[test]
fn full_atlas_evicts_stale_entries_and_returns_atlas_full_without_panicking() {
    // 64x64 atlas with 1px padding holds a 2x2 grid of 31x31 entries (31 + 1 + 31 = 63 <= 64).
    let mut packer = CookieAtlasPacker::new(64, 64);

    packer.begin_frame();
    for i in 1..=4 {
        assert!(packer.place(key(i), 31, 31, CookieStamp::Manual(1)).is_ok());
    }
    // 5th active entry in the same frame cannot fit -> AtlasFull (never panics).
    assert_eq!(
        packer.place(key(5), 31, 31, CookieStamp::Manual(1)),
        Err(CookieAtlasError::AtlasFull)
    );

    // Next frame: only key(1) stays active, so stale keys 2..=4 evict on demand.
    packer.begin_frame();
    assert!(packer.touch_if_unchanged(key(1), &CookieStamp::Manual(1)).is_some());
    let placed = packer.place(key(5), 31, 31, CookieStamp::Manual(1)).unwrap();
    assert!(placed.repacked);
    assert!(placed.needs_copy);
    assert_eq!(packer.stats().repack_count, 1);
    assert_eq!(packer.stats().resident_count, 2);
}

#[test]
fn runtime_and_render_texture_change_stamps_bump_only_on_write() {
    let mut world = World::new();
    let mut runtime_reg = RuntimeTextureRegistry::new();
    let rt_handle = runtime_reg
        .create(4, 4, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
        .unwrap();
    let mut render_reg = RuntimeRenderTextureRegistry::new();
    let render_handle = render_reg.create(4, 4, TextureFormat::Rgba8UnormSrgb).unwrap();
    world.insert_resource(runtime_reg);
    world.insert_resource(render_reg);

    let runtime_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(rt_handle.value()));
    let render_ref = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(render_handle.value()));

    let mut packer = CookieAtlasPacker::new(256, 128);
    packer.begin_frame();
    let (s1, w1, h1) = inspect_cookie_source(&world, runtime_ref).unwrap();
    let p1 = packer.place(CookieKey::Cookie(runtime_ref), w1, h1, s1).unwrap();
    assert!(p1.needs_copy);
    let (rs1, rw1, rh1) = inspect_cookie_source(&world, render_ref).unwrap();
    let rp1 = packer.place(CookieKey::Cookie(render_ref), rw1, rh1, rs1).unwrap();
    assert!(rp1.needs_copy);

    // Idle frame: neither runtime nor render texture changed.
    packer.begin_frame();
    let (s2, _, _) = inspect_cookie_source(&world, runtime_ref).unwrap();
    assert!(packer.touch_if_unchanged(CookieKey::Cookie(runtime_ref), &s2).is_some());
    let (rs2, _, _) = inspect_cookie_source(&world, render_ref).unwrap();
    assert!(packer.touch_if_unchanged(CookieKey::Cookie(render_ref), &rs2).is_some());

    // Mutate runtime pixel and mark render texture written -> stamps advance.
    world
        .resource_mut::<RuntimeTextureRegistry>()
        .set_pixel(rt_handle, 0, 0, acacia_core::Vector4::new(1.0, 0.0, 0.0, 1.0))
        .unwrap();
    assert!(
        world
            .resource_mut::<RuntimeRenderTextureRegistry>()
            .mark_written(render_handle)
    );

    packer.begin_frame();
    let (s3, w3, h3) = inspect_cookie_source(&world, runtime_ref).unwrap();
    assert!(packer.touch_if_unchanged(CookieKey::Cookie(runtime_ref), &s3).is_none());
    assert!(
        packer
            .place(CookieKey::Cookie(runtime_ref), w3, h3, s3)
            .unwrap()
            .needs_copy
    );
    let (rs3, rw3, rh3) = inspect_cookie_source(&world, render_ref).unwrap();
    assert!(packer.touch_if_unchanged(CookieKey::Cookie(render_ref), &rs3).is_none());
    assert!(
        packer
            .place(CookieKey::Cookie(render_ref), rw3, rh3, rs3)
            .unwrap()
            .needs_copy
    );
}

#[test]
fn loading_asset_returns_not_ready_without_allocating_atlas_space() {
    let mut world = World::new();
    world.insert_resource(AssetServer::new());
    let id = AssetId::new();
    let tex_ref = texture_ref_from_parts(TextureRefParts::Texture(id));

    let mut atlas = CookieAtlas::with_limits(128, 64);
    atlas.begin_frame();
    assert_eq!(
        atlas.resolve_cookie(&mut world, tex_ref),
        Err(CookieAtlasError::NotReady)
    );
    assert_eq!(atlas.stats().resident_count, 0);
    assert_eq!(atlas.stats().copy_count, 0);
    assert!(atlas.view().is_none());
    assert_eq!(
        atlas.resolve_cookie(&mut world, TextureRef::nil()),
        Err(CookieAtlasError::NotReady)
    );
}

#[test]
fn failed_full_atlas_placement_leaves_active_and_stale_entries_unmoved_and_unrepacked() {
    // Default 2048x2048 atlas with 512x512 max slots and 1px padding holds
    // 9 full-size cookies (3x3 = 1538x1538) plus small cookies in leftover
    // strips; a 10th 512x512 cookie cannot fit even if the small entry is
    // evicted.
    let mut packer = CookieAtlasPacker::new(LIGHT_COOKIE_ATLAS_SIZE, LIGHT_COOKIE_MAX_SLOT_SIZE);
    packer.begin_frame();
    let mut initial_rects = Vec::new();
    for i in 1..=9 {
        let placement = packer.place(key(i), 512, 512, CookieStamp::Manual(i as u64)).unwrap();
        initial_rects.push((key(i), placement.rect));
    }
    let small_key = key(100);
    let small_rect = packer.place(small_key, 32, 32, CookieStamp::Manual(100)).unwrap().rect;

    // Frame 2: the 9 full-size cookies are active, the small entry is
    // untouched, and a 10th 512x512 cookie arrives.
    packer.begin_frame();
    for i in 1..=9 {
        assert!(
            packer
                .touch_if_unchanged(key(i), &CookieStamp::Manual(i as u64))
                .is_some()
        );
    }
    assert_eq!(
        packer.place(key(10), 512, 512, CookieStamp::Manual(10)),
        Err(CookieAtlasError::AtlasFull)
    );
    assert_eq!(packer.stats().repack_count, 0, "failed placement must not repack");
    assert_eq!(
        packer.rect_of(small_key),
        Some(small_rect),
        "failed placement must not evict unrelated entries"
    );
    for (k, rect) in &initial_rects {
        assert_eq!(packer.rect_of(*k), Some(*rect), "active entry moved without copy");
        assert!(!packer.needs_recopy(*k));
    }
}

#[test]
fn mark_active_protects_later_in_use_entries_and_repack_marks_moved_entries_for_recopy() {
    let mut packer = CookieAtlasPacker::new(64, 64);
    packer.begin_frame();
    let r1 = packer.place(key(1), 31, 31, CookieStamp::Manual(1)).unwrap().rect;
    let _r2 = packer.place(key(2), 31, 31, CookieStamp::Manual(2)).unwrap().rect;
    let _r3 = packer.place(key(3), 31, 31, CookieStamp::Manual(3)).unwrap().rect;
    let r4 = packer.place(key(4), 31, 31, CookieStamp::Manual(4)).unwrap().rect;

    // Frame 2: mark key(1) and key(4) active up front, leave key(2) and key(3)
    // stale, then place key(5) BEFORE touching key(4). key(4) must survive the
    // repack and be marked needs_recopy if its rect changed.
    packer.begin_frame();
    packer.mark_active(key(1));
    packer.mark_active(key(4));
    let placed = packer.place(key(5), 31, 31, CookieStamp::Manual(5)).unwrap();
    assert!(placed.repacked);
    assert_eq!(packer.stats().repack_count, 1);
    assert!(packer.contains_key(key(1)));
    assert!(packer.contains_key(key(4)));
    assert!(packer.contains_key(key(5)));
    assert!(!packer.contains_key(key(2)));
    assert!(!packer.contains_key(key(3)));

    let new_r1 = packer.rect_of(key(1)).unwrap();
    let new_r4 = packer.rect_of(key(4)).unwrap();
    assert_eq!(packer.needs_recopy(key(1)), new_r1 != r1);
    assert_eq!(packer.needs_recopy(key(4)), new_r4 != r4);
    assert_ne!(new_r4, r4, "key(4) should pack into a freed earlier slot");
    assert_eq!(
        packer.touch_if_unchanged(key(4), &CookieStamp::Manual(4)),
        None,
        "moved entry must force a re-copy before reuse"
    );
    let recopied = packer.place(key(4), 31, 31, CookieStamp::Manual(4)).unwrap();
    assert!(recopied.needs_copy);
    assert_eq!(recopied.rect, new_r4);
    assert!(!packer.needs_recopy(key(4)));
}

#[test]
fn idle_eviction_and_clear_drop_unused_entries_and_pinned_assets() {
    let mut packer = CookieAtlasPacker::new(128, 64);
    let k1 = key(1);
    let k2 = key(2);

    packer.begin_frame();
    packer.place(k1, 32, 32, CookieStamp::Manual(1)).unwrap();
    packer.place(k2, 32, 32, CookieStamp::Manual(2)).unwrap();

    for _ in 0..COOKIE_ATLAS_IDLE_EVICT_FRAMES {
        packer.begin_frame();
        assert!(packer.touch_if_unchanged(k1, &CookieStamp::Manual(1)).is_some());
    }
    let evicted = packer.evict_idle(COOKIE_ATLAS_IDLE_EVICT_FRAMES);
    assert_eq!(evicted, 1);
    assert!(packer.contains_key(k1));
    assert!(!packer.contains_key(k2));

    packer.clear();
    assert!(packer.is_empty());
    assert_eq!(packer.stats().resident_count, 0);
}

#[test]
fn unsupported_cookie_copy_does_not_register_slot_or_report_unchanged() {
    let crate::timestamp_test_support::Fixture { gpu, raw: _raw } =
        crate::timestamp_test_support::Fixture::with_resources();
    let mut world = World::new();
    world.insert_resource(gpu);
    let mut render_reg = RuntimeRenderTextureRegistry::new();
    // Without FilterGpu in the world, CookieAtlas uses the CPU fallback which
    // rejects RenderTextures (no CPU pixels) as Unsupported.
    let rt_handle = render_reg.create(8, 8, TextureFormat::Rgba8UnormSrgb).unwrap();
    world.insert_resource(render_reg);

    let tex_ref = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(rt_handle.value()));
    let mut atlas = CookieAtlas::with_limits(128, 64);

    atlas.begin_frame();
    assert_eq!(
        atlas.resolve_cookie(&mut world, tex_ref),
        Err(CookieAtlasError::Unsupported)
    );
    assert_eq!(atlas.stats().resident_count, 0);
    assert_eq!(atlas.stats().copy_count, 0);

    // Next frame must still return Unsupported, never a cached unwritten rect.
    atlas.begin_frame();
    assert_eq!(
        atlas.resolve_cookie(&mut world, tex_ref),
        Err(CookieAtlasError::Unsupported)
    );
    assert_eq!(atlas.stats().resident_count, 0);
}

#[test]
fn clear_and_idle_eviction_release_gpu_atlas_when_empty() {
    let crate::timestamp_test_support::Fixture { gpu, raw: _raw } =
        crate::timestamp_test_support::Fixture::with_resources();
    let mut world = World::new();
    world.insert_resource(gpu);
    let mut runtime_reg = RuntimeTextureRegistry::new();
    let rt_handle = runtime_reg
        .create(4, 4, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
        .unwrap();
    world.insert_resource(runtime_reg);

    let tex_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(rt_handle.value()));
    let mut atlas = CookieAtlas::with_limits(128, 64);

    atlas.begin_frame();
    assert!(atlas.resolve_cookie(&mut world, tex_ref).is_ok());
    assert!(atlas.view().is_some());
    assert_eq!(atlas.stats().resident_count, 1);

    for _ in 0..COOKIE_ATLAS_IDLE_EVICT_FRAMES {
        atlas.begin_frame();
    }
    assert_eq!(atlas.evict_idle(COOKIE_ATLAS_IDLE_EVICT_FRAMES), 1);
    assert!(atlas.view().is_none(), "evicting last entry must release GPU atlas");
    assert_eq!(atlas.stats().resident_count, 0);

    atlas.begin_frame();
    assert!(atlas.resolve_cookie(&mut world, tex_ref).is_ok());
    assert!(atlas.view().is_some());
    atlas.clear_and_release_gpu();
    assert!(atlas.view().is_none());
    assert_eq!(atlas.stats().resident_count, 0);
}
