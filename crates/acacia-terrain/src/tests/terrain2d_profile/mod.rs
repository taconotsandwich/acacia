use super::*;

const TEXTURE: &str = "0b5c3f4e-2d71-4a8e-9f10-6c2b7d8e9a01";
const NORMAL_MAP: &str = "1c6d4a5f-3e82-4b9f-8a21-7d3c8e9fab12";
const GROUND: &str = "2d7e5b6a-4f93-4cae-9b32-8e4d9fa0bc23";
const GROUND_ALT: &str = "3e8f6c7b-5a04-4dbf-8c43-9f5ea0b1cd34";
const WALL: &str = "4f907d8c-6b15-4ec0-9d54-a06fb1c2de45";
const CORNER: &str = "50a18e9d-7c26-4fd1-8e65-b170c2d3ef56";

fn id(text: &str) -> AssetId {
    text.parse().expect("test uuid")
}

/// The source as authored, baked as the importer's typed path bakes it:
/// the TOML document becomes a binary value as written.
fn bake(source: &str) -> Vec<u8> {
    let value: acacia_binary::Value = toml::from_str(source).expect("profile source parses");
    acacia_binary::binary_value::encode(&value).unwrap()
}

fn load(source: &str) -> Result<(ShapeProfile, Vec<AssetId>), AssetError> {
    let mut ctx = LoadContext::new(AssetId::new());
    let profile = ShapeProfileLoader.load(&bake(source), &mut ctx)?;
    Ok((profile, ctx.dependencies))
}

fn range(start: f32, end: f32) -> StoredShapeAngleRange {
    StoredShapeAngleRange {
        start,
        end,
        order: 0,
        sprites: vec![id(GROUND)],
    }
}

fn stored(ranges: Vec<StoredShapeAngleRange>) -> StoredShapeProfile {
    StoredShapeProfile {
        angle_ranges: ranges,
        ..StoredShapeProfile::default()
    }
}

#[test]
fn profile_source_bakes_with_sprite_and_texture_dependencies() {
    let source = format!(
        r#"
type = "acacia.terrain.shapeprofile"

[fill]
texture = "{TEXTURE}"
normal_map = "{NORMAL_MAP}"
offset = 0.25

[[angle_ranges]]
start = -45.0
end = 45.0
order = 0
sprites = ["{GROUND}", "{GROUND_ALT}"]

[[angle_ranges]]
start = 45.0
end = 135.0
order = 1
sprites = ["{WALL}"]

[[corners]]
kind = "outer_top_left"
sprite = "{CORNER}"
"#
    );
    let (profile, dependencies) = load(&source).expect("profile loads");

    assert_eq!(profile.fill.texture, Some(id(TEXTURE)));
    assert_eq!(profile.fill.normal_map, Some(id(NORMAL_MAP)));
    assert_eq!(profile.fill.offset, 0.25);
    assert_eq!(profile.angle_ranges.len(), 2);
    let ground = &profile.angle_ranges[0];
    assert_eq!((ground.start, ground.end, ground.order), (-45.0, 45.0, 0));
    let ground_sprites: Vec<AssetId> = ground.sprites.iter().map(Handle::id).collect();
    assert_eq!(ground_sprites, vec![id(GROUND), id(GROUND_ALT)]);
    assert_eq!(profile.angle_ranges[1].order, 1);
    assert_eq!(
        profile
            .corner_sprite(ShapeCornerKind::OuterTopLeft)
            .map(Handle::id),
        Some(id(CORNER))
    );
    assert!(
        profile
            .corner_sprite(ShapeCornerKind::InnerTopLeft)
            .is_none()
    );
    assert_eq!(
        dependencies,
        vec![
            id(TEXTURE),
            id(NORMAL_MAP),
            id(GROUND),
            id(GROUND_ALT),
            id(WALL),
            id(CORNER)
        ]
    );

    // A profile with nothing but its type is valid and draws nothing.
    let (empty, dependencies) =
        load(r#"type = "acacia.terrain.shapeprofile""#).expect("empty profile loads");
    assert!(empty.fill.texture.is_none());
    assert!(empty.angle_ranges.is_empty());
    assert!(dependencies.is_empty());

    // Unknown keys are authoring mistakes, not silently dropped.
    assert!(load("[fill]\ntexure = \"x\"").is_err());
}

#[test]
fn overlapping_angle_ranges_are_rejected() {
    assert_eq!(
        ShapeProfile::from_stored(stored(vec![range(-45.0, 45.0), range(30.0, 90.0)])).err(),
        Some(ShapeProfileError::OverlappingRanges {
            first: 0,
            second: 1
        })
    );
    // Sharing an end is not an overlap.
    assert!(ShapeProfile::from_stored(stored(vec![range(-45.0, 45.0), range(45.0, 90.0)])).is_ok());
    // A range inside another overlaps it.
    assert!(
        ShapeProfile::from_stored(stored(vec![range(-90.0, 90.0), range(-10.0, 10.0)])).is_err()
    );

    assert_eq!(
        ShapeProfile::from_stored(stored(vec![range(-200.0, 0.0)])).err(),
        Some(ShapeProfileError::RangeOutOfBounds { index: 0 })
    );
    assert_eq!(
        ShapeProfile::from_stored(stored(vec![range(10.0, 10.0)])).err(),
        Some(ShapeProfileError::EmptyRange { index: 0 })
    );
    let mut bare = range(0.0, 10.0);
    bare.sprites.clear();
    assert_eq!(
        ShapeProfile::from_stored(stored(vec![bare])).err(),
        Some(ShapeProfileError::RangeWithoutSprites { index: 0 })
    );
    let corner = StoredShapeCorner {
        kind: ShapeCornerKind::InnerBottomRight,
        sprite: id(CORNER),
    };
    let twice = StoredShapeProfile {
        corners: vec![corner.clone(), corner],
        ..StoredShapeProfile::default()
    };
    assert_eq!(
        ShapeProfile::from_stored(twice).err(),
        Some(ShapeProfileError::DuplicateCorner {
            kind: ShapeCornerKind::InnerBottomRight
        })
    );

    // The loader refuses the same profile and names the problem.
    let source = format!(
        "[[angle_ranges]]\nstart = 0.0\nend = 90.0\nsprites = [\"{GROUND}\"]\n\n\
         [[angle_ranges]]\nstart = 60.0\nend = 120.0\nsprites = [\"{WALL}\"]\n"
    );
    let error = load(&source).expect_err("overlap is refused");
    assert!(error.to_string().contains("overlap"), "{error}");
}

#[test]
fn angle_lookup_picks_the_containing_range() {
    let profile = ShapeProfile::from_stored(stored(vec![
        range(-45.0, 45.0),
        range(45.0, 135.0),
        range(-135.0, -45.0),
    ]))
    .expect("valid ranges");
    let start = |degrees: f32| profile.range_for_angle(degrees).map(|range| range.start);

    assert_eq!(start(0.0), Some(-45.0));
    assert_eq!(start(90.0), Some(45.0));
    assert_eq!(start(-90.0), Some(-135.0));
    // A shared end belongs to the first range listed.
    assert_eq!(start(45.0), Some(-45.0));
    assert_eq!(start(135.0), Some(45.0));
    // Facing down matches nothing, so those segments get no edge sprite.
    assert_eq!(start(180.0), None);
    assert_eq!(start(-150.0), None);
}
