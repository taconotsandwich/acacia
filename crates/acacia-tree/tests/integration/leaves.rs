use crate::support::fixture;
use crate::tree_object;
use crate::types::{TreeAction, TreeDamage};
use acacia_core::engine::EntityBits;
use acacia_core::{
    Asset, AssetRef, Color, Color32, Entity, Matrix4x4, Quaternion, RangeInt, Rect, RectInt, Resource, Vector2,
    Vector2Int, Vector3, Vector3Int, Vector4,
};
use acacia_tree::LoadMode;
use uuid::Uuid;

pub struct TextureAsset;
impl Resource for TextureAsset {}

impl Asset for TextureAsset {
    const TYPE_NAME: &'static str = "test.texture";
}

/// The managed `TreeLeafSet`, field for field.
#[derive(Debug, PartialEq)]
struct TreeLeafSet {
    big: i64,
    color: Color,
    color32: Color32,
    count: i32,
    damage: TreeDamage,
    entity: Entity,
    flag: bool,
    huge: u64,
    id: Uuid,
    letter: char,
    matrix: Matrix4x4,
    maybe: Option<i32>,
    precise: f64,
    present: Option<i32>,
    range: RangeInt,
    rect: Rect,
    rect_int: RectInt,
    rotation: Quaternion,
    short_value: i16,
    small: u8,
    speed: f32,
    texture: AssetRef<TextureAsset>,
    tiny: i8,
    title: Option<String>,
    unsigned_count: u32,
    ushort_value: u16,
    v2: Vector2,
    v2i: Vector2Int,
    v3: Vector3,
    v3i: Vector3Int,
    v4: Vector4,
}

impl Default for TreeLeafSet {
    fn default() -> Self {
        Self {
            big: i64::MIN,
            color: Color::new(0.25, 0.5, 0.75, 1.0),
            color32: Color32::new(1, 2, 3, 4),
            count: 7,
            damage: TreeDamage::Fire,
            entity: Entity::new(0, 0),
            flag: true,
            huge: u64::MAX,
            id: uuid("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0"),
            letter: 'é',
            matrix: Matrix4x4::IDENTITY,
            maybe: None,
            precise: 0.1,
            present: Some(4),
            range: RangeInt::new(5, 6),
            rect: Rect::new(1.0, 2.0, 3.0, 4.0),
            rect_int: RectInt::new(Vector2Int::new(1, 2), Vector2Int::new(3, 4)),
            rotation: Quaternion::IDENTITY,
            short_value: -300,
            small: 200,
            speed: 1.5,
            texture: AssetRef::nil(),
            tiny: -3,
            title: Some(String::from("hero")),
            unsigned_count: 4_000_000_000,
            ushort_value: 60000,
            v2: Vector2::new(1.0, 2.0),
            v2i: Vector2Int::new(-1, 2),
            v3: Vector3::new(1.0, 2.0, 3.0),
            v3i: Vector3Int::new(1, -2, 3),
            v4: Vector4::new(1.0, 2.0, 3.0, 4.0),
        }
    }
}

tree_object!(
    TreeLeafSet,
    "Acacia.Engine.Tests.TreeLeafSet",
    [
        big,
        color,
        color32,
        count,
        damage,
        entity,
        flag,
        huge,
        id,
        letter,
        matrix,
        maybe,
        precise,
        present,
        range,
        rect,
        rect_int,
        rotation,
        short_value,
        small,
        speed,
        texture,
        tiny,
        title,
        unsigned_count,
        ushort_value,
        v2,
        v2i,
        v3,
        v3i,
        v4,
    ]
);

fn uuid(text: &str) -> Uuid {
    Uuid::try_parse(text).expect("a GUID")
}

/// The value `SerializationGoldenTests.TreeLeaves_MatchTheFixture` writes.
fn sample() -> TreeLeafSet {
    let entity_bits = -5i64 as u64;
    TreeLeafSet {
        tiny: i8::MIN,
        small: u8::MAX,
        short_value: i16::MIN,
        ushort_value: u16::MAX,
        count: i32::MIN,
        unsigned_count: u32::MAX,
        big: i64::MAX,
        huge: u64::MAX - 1,
        letter: 'é',
        speed: -0.25,
        title: Some(String::from("Inspécteur 世")),
        damage: TreeDamage::Ice,
        id: uuid("00112233-4455-6677-8899-aabbccddeeff"),
        v2: Vector2::new(-1.0, 0.5),
        rotation: Quaternion::new(0.5, 0.5, 0.5, 0.5),
        matrix: Matrix4x4::create_scale(Vector3::splat(2.0))
            * Matrix4x4::create_translation(Vector3::new(1.0, 2.0, 3.0)),
        color32: Color32::new(9, 8, 7, 6),
        rect: Rect::new(-1.0, -2.0, 5.0, 6.0),
        v2i: Vector2Int::new(i32::MIN, i32::MAX),
        entity: Entity::new(entity_bits as u32, (entity_bits >> 32) as u32),
        texture: AssetRef::from_uuid(uuid("6f9619ff-8b86-d011-b42d-00cf4fc964ff")),
        maybe: None,
        present: Some(12),
        ..TreeLeafSet::default()
    }
}

#[test]
fn leaves_write_the_csharp_fixture() {
    let bytes = fixture("leaves.aval");
    assert_eq!(acacia_tree::write(&mut sample()).expect("writes"), bytes);
}

#[test]
fn leaves_read_back_to_the_same_value_and_bytes() {
    let bytes = fixture("leaves.aval");
    let mut read: TreeLeafSet = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads");
    assert_eq!(read, sample());
    assert_eq!(acacia_tree::write(&mut read).expect("rewrites"), bytes);
}

#[test]
fn an_undeclared_enum_value_fails_strict_and_keeps_the_field_lenient() {
    let bytes = fixture("enum_undeclared.invalid.aval");
    let error = acacia_tree::read::<TreeAction>(&bytes, LoadMode::Strict).expect_err("strict");
    assert_eq!(
        (error.path(), error.detail()),
        ("damage_type", "99 is not a declared TreeDamage value.")
    );
    let lenient: TreeAction = acacia_tree::read(&bytes, LoadMode::Lenient).expect("lenient");
    assert_eq!((lenient.damage_type, lenient.power), (TreeDamage::Blunt, 5));
}

#[test]
fn an_unknown_key_fails_strict_and_is_ignored_lenient() {
    let bytes = fixture("unknown_key.invalid.aval");
    let error = acacia_tree::read::<TreeAction>(&bytes, LoadMode::Strict).expect_err("strict");
    assert_eq!((error.path(), error.detail()), ("bogus", "unknown key."));
    let lenient: TreeAction = acacia_tree::read(&bytes, LoadMode::Lenient).expect("lenient");
    assert_eq!((lenient.name.as_str(), lenient.power), ("jab", 2));
}
