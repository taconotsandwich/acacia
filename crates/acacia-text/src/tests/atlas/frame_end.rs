use super::*;
use acacia_ecs::World;

/// The built-in missing-glyph box of a face no font database holds: 16px
/// asks for a 10x16 bitmap, so two fit a 32x32 atlas and a third does not.
fn box_glyph(glyph_id: u16, font_size: f32) -> (GlyphKey, cosmic_text::CacheKey) {
    let font_id = cosmic_text::fontdb::ID::dummy();
    let (cache_key, _, _) = cosmic_text::CacheKey::new(
        font_id,
        glyph_id,
        font_size,
        (0.0, 0.0),
        cosmic_text::fontdb::Weight::NORMAL,
        cosmic_text::CacheKeyFlags::empty(),
    );
    (upright(font_id, glyph_id, font_size, 1.0), cache_key)
}

fn place(atlas: &mut GlyphAtlas, fonts: &mut FontSystem, glyph_id: u16) -> Result<AtlasRegion, TextError> {
    let (key, cache_key) = box_glyph(glyph_id, 16.0);
    atlas.get_or_insert(fonts, key, cache_key)
}

fn region(atlas: &GlyphAtlas, glyph_id: u16) -> Option<AtlasRegion> {
    atlas.lookup(&box_glyph(glyph_id, 16.0).0).copied()
}

const FULL: Result<AtlasRegion, TextError> = Err(TextError::AtlasFull { width: 32, height: 32 });

/// One frame that shows glyphs 1, 2 and 3 in an atlas that holds two.
fn show_three(atlas: &mut GlyphAtlas, fonts: &mut FontSystem) -> [Result<AtlasRegion, TextError>; 3] {
    [1, 2, 3].map(|glyph_id| place(atlas, fonts, glyph_id))
}

#[test]
fn a_full_atlas_turns_a_glyph_away_and_moves_nothing_it_holds_before_the_frame_ends() {
    let mut fonts = FontSystem::new();
    let mut atlas = GlyphAtlas::sized(32, 32);
    let first = place(&mut atlas, &mut fonts, 1).unwrap();
    let second = place(&mut atlas, &mut fonts, 2).unwrap();
    let pixels = (read_region(&atlas, first), read_region(&atlas, second));
    let revisions = (atlas.placement_revision(), atlas.data_revision());

    assert_eq!(place(&mut atlas, &mut fonts, 3), FULL);

    assert_eq!(region(&atlas, 1), Some(first));
    assert_eq!(region(&atlas, 2), Some(second));
    assert_eq!((read_region(&atlas, first), read_region(&atlas, second)), pixels);
    assert_eq!((atlas.placement_revision(), atlas.data_revision()), revisions);
}

#[test]
fn the_frame_end_after_a_glyph_was_turned_away_empties_the_atlas_for_the_next_frame() {
    let mut fonts = FontSystem::new();
    let mut atlas = GlyphAtlas::sized(32, 32);
    assert_eq!(show_three(&mut atlas, &mut fonts)[2], FULL);
    atlas.clear_dirty();
    let revisions = (atlas.placement_revision(), atlas.data_revision());
    let mut world = World::new();
    world.insert_resource(atlas);

    glyph_atlas_frame_end_system(&mut world);

    let mut atlas = world.resource_mut::<GlyphAtlas>();
    assert_eq!(atlas.glyph_count(), 0);
    assert!(atlas.data().iter().all(|&texel| texel == 0));
    assert_ne!(
        atlas.placement_revision(),
        revisions.0,
        "every consumer places its text again"
    );
    assert_ne!(atlas.data_revision(), revisions.1);
    assert!(atlas.is_dirty(), "the emptied texture is uploaded");
    assert_eq!((atlas.width(), atlas.height()), (32, 32));
    assert!(
        place(&mut atlas, &mut fonts, 3).is_ok(),
        "the glyph turned away fits the emptied atlas"
    );
}

#[test]
fn a_frame_end_that_turned_nothing_away_keeps_the_atlas() {
    let mut fonts = FontSystem::new();
    let mut atlas = GlyphAtlas::sized(32, 32);
    let first = place(&mut atlas, &mut fonts, 1).unwrap();
    let second = place(&mut atlas, &mut fonts, 2).unwrap();
    let revision = atlas.placement_revision();

    atlas.end_frame();

    assert_eq!((region(&atlas, 1), region(&atlas, 2)), (Some(first), Some(second)));
    assert_eq!(atlas.placement_revision(), revision);
}

/// Text on screen that alone needs more room than the atlas has would empty
/// it at every frame end and draw a different part of itself each frame.
#[test]
fn text_that_fills_the_atlas_again_right_after_a_clear_keeps_its_glyphs_from_then_on() {
    let mut fonts = FontSystem::new();
    let mut atlas = GlyphAtlas::sized(32, 32);
    assert_eq!(show_three(&mut atlas, &mut fonts)[2], FULL);
    atlas.end_frame();
    assert_eq!(atlas.glyph_count(), 0);

    let refilled = show_three(&mut atlas, &mut fonts);
    assert!(refilled[0].is_ok() && refilled[1].is_ok());
    assert_eq!(refilled[2], FULL);
    atlas.end_frame();
    let revision = atlas.placement_revision();

    for _ in 0..3 {
        assert_eq!(show_three(&mut atlas, &mut fonts), refilled);
        atlas.end_frame();
        assert_eq!(atlas.placement_revision(), revision);
    }
}

#[test]
fn clearing_resumes_after_a_frame_that_turns_no_glyph_away() {
    let mut fonts = FontSystem::new();
    let mut atlas = GlyphAtlas::sized(32, 32);
    assert_eq!(show_three(&mut atlas, &mut fonts)[2], FULL);
    atlas.end_frame();
    assert_eq!(show_three(&mut atlas, &mut fonts)[2], FULL);
    atlas.end_frame();
    assert_eq!(atlas.glyph_count(), 2, "the text alone filled the atlas again");

    place(&mut atlas, &mut fonts, 1).unwrap();
    atlas.end_frame();
    assert_eq!(place(&mut atlas, &mut fonts, 4), FULL);
    atlas.end_frame();

    assert_eq!(atlas.glyph_count(), 0);
}

#[test]
fn a_glyph_larger_than_the_largest_atlas_is_refused_for_good_and_never_clears_it() {
    let mut fonts = FontSystem::new();
    let mut atlas = GlyphAtlas::sized(32, 32);
    place(&mut atlas, &mut fonts, 1).unwrap();
    let (key, cache_key) = box_glyph(9, 40.0);
    let too_large = Err(TextError::AtlasResizeExceeded { max: 32 });

    assert_eq!(atlas.get_or_insert(&mut fonts, key, cache_key), too_large);
    atlas.end_frame();
    assert_eq!(show_three(&mut atlas, &mut fonts)[2], FULL);
    atlas.end_frame();

    assert_eq!(atlas.glyph_count(), 0, "only the glyph turned away for room cleared it");
    assert_eq!(atlas.get_or_insert(&mut fonts, key, cache_key), too_large);
}

#[test]
fn a_glyph_more_than_twice_the_atlas_grows_it_until_it_fits() {
    let mut fonts = FontSystem::new();
    let mut atlas = GlyphAtlas::sized(8, 64);
    let (key, cache_key) = box_glyph(9, 40.0);

    assert!(atlas.get_or_insert(&mut fonts, key, cache_key).is_ok());
    assert_eq!((atlas.width(), atlas.height()), (64, 64));
}
