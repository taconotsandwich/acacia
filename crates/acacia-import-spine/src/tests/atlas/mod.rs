use super::*;

#[test]
fn parses_multi_page_spine42_and_legacy_atlas_syntax() {
    let text = r#"
hero.png
size: 256, 128
format: RGBA8888
filter: Linear, Linear
repeat: xy
pma: true
scale: 0.5
body
  bounds: 10, 20, 40, 60
  offsets: 2, 4, 48, 68
  rotate: 90
  split: 4, 4, 6, 6
  pad: 1, 1, 2, 2
  index: -1
weapons/sword
  xy: 100, 10
  size: 20, 80
  orig: 24, 84
  offset: 2, 2
  rotate: true
  index: 2

hero_fx.png
size: 64, 64
filter: Nearest, Nearest
repeat: none
pma: false
spark
  bounds: 0, 0, 16, 16
  rotate: 270
"#;
    let atlas = parse_spine_atlas(text).expect("valid multi-page atlas");
    assert_eq!(atlas.pages.len(), 2);
    assert_eq!(atlas.pages[0].name, "hero.png");
    assert_eq!(atlas.pages[0].width, 256);
    assert_eq!(atlas.pages[0].height, 128);
    assert!(atlas.pages[0].premultiplied_alpha);
    assert_eq!(atlas.pages[0].repeat, SpineAtlasRepeat::XY);
    assert!((atlas.pages[0].scale - 0.5).abs() < 1e-6);
    assert_eq!(atlas.pages[1].name, "hero_fx.png");
    assert!(!atlas.pages[1].premultiplied_alpha);

    assert_eq!(atlas.regions.len(), 3);
    let body = atlas.find_region("body").unwrap();
    assert_eq!(body.page_index, 0);
    assert_eq!((body.x, body.y, body.width, body.height), (10, 20, 40, 60));
    assert_eq!(body.degrees, 90);
    assert_eq!(body.packed_width(), 60);
    assert_eq!(body.packed_height(), 40);
    assert_eq!(body.split, Some([4, 4, 6, 6]));
    assert_eq!(body.pad, Some([1, 1, 2, 2]));

    let sword = atlas.find_region_indexed("weapons/sword", 2).unwrap();
    assert_eq!(sword.degrees, 90);
    assert_eq!((sword.original_width, sword.original_height), (24, 84));

    let spark = atlas.find_region("spark").unwrap();
    assert_eq!(spark.page_index, 1);
    assert_eq!(spark.degrees, 270);
}

#[test]
fn maps_uvs_across_all_rotations() {
    let make_region = |degrees: u16| SpineAtlasRegion {
        page_index: 0,
        name: "r".to_owned(),
        x: 20,
        y: 10,
        width: 40,
        height: 20,
        offset_x: 0,
        offset_y: 0,
        original_width: 40,
        original_height: 20,
        degrees,
        split: None,
        pad: None,
        index: -1,
    };

    let r0 = make_region(0);
    let uv00 = r0.map_uv(0.0, 0.0, 100, 100);
    let uv11 = r0.map_uv(1.0, 1.0, 100, 100);
    assert!((uv00 - Vec2::new(0.2, 0.1)).length() < 1e-5);
    assert!((uv11 - Vec2::new(0.6, 0.3)).length() < 1e-5);

    let r90 = make_region(90);
    let uv90_tl = r90.map_uv(0.0, 0.0, 100, 100);
    let uv90_bl = r90.map_uv(0.0, 1.0, 100, 100);
    assert!((uv90_tl - Vec2::new(0.4, 0.1)).length() < 1e-5);
    assert!((uv90_bl - Vec2::new(0.2, 0.1)).length() < 1e-5);

    let r180 = make_region(180);
    let uv180_tl = r180.map_uv(0.0, 0.0, 100, 100);
    assert!((uv180_tl - Vec2::new(0.6, 0.3)).length() < 1e-5);

    let r270 = make_region(270);
    let uv270_tl = r270.map_uv(0.0, 0.0, 100, 100);
    assert!((uv270_tl - Vec2::new(0.2, 0.5)).length() < 1e-5);
}

#[test]
fn rejects_empty_atlas_and_invalid_rotation_or_tuple() {
    assert!(matches!(parse_spine_atlas("   \n\n"), Err(SpineAtlasError::EmptyAtlas)));
    let bad_rot = "p.png\nsize: 32, 32\nr\n  bounds: 0, 0, 8, 8\n  rotate: 45\n";
    assert!(matches!(
        parse_spine_atlas(bad_rot),
        Err(SpineAtlasError::InvalidRotation { line: 5, .. })
    ));
    let bad_tuple = "p.png\nsize: 32\n";
    assert!(matches!(
        parse_spine_atlas(bad_tuple),
        Err(SpineAtlasError::InvalidTuple {
            line: 2,
            expected: 2,
            ..
        })
    ));
}

#[test]
fn rejects_region_outside_page_bounds_or_overflowing_u32() {
    let overflow_atlas = "p.png\nsize: 64, 64\nhero_arm\n  bounds: 4294967290, 0, 16, 16\n";
    let err_overflow = parse_spine_atlas(overflow_atlas)
        .expect_err("overflowing region bounds must fail")
        .to_string();
    assert!(err_overflow.contains("hero_arm"), "{err_overflow}");

    let outside_atlas = "p.png\nsize: 32, 32\nhero_leg\n  bounds: 20, 0, 16, 16\n";
    let err_outside = parse_spine_atlas(outside_atlas)
        .expect_err("out-of-page region bounds must fail")
        .to_string();
    assert!(err_outside.contains("hero_leg"), "{err_outside}");
}
