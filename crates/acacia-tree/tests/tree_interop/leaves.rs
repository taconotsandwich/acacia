#![allow(non_snake_case)]

use crate::support::fixture;
use crate::tree_object;
use acacia_core::{AssetRef, Entity, Resource};
use acacia_tree::{Color, Color32, LoadMode, RangeInt, Rect, RectInt, TreeEnum};
use glam::{IVec2, IVec3, Mat4, Quat, Vec2, Vec3, Vec4};
use uuid::Uuid;

/// The managed `TreeDamage { Blunt, Fire = 3, Ice }`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TreeDamage {
    #[default]
    Blunt,
    Fire,
    Ice,
}

impl TreeEnum for TreeDamage {
    const TYPE_NAME: &'static str = "TreeDamage";
    const MEMBERS: &'static [(&'static str, i64, Self)] = &[
        ("Blunt", 0, Self::Blunt),
        ("Fire", 3, Self::Fire),
        ("Ice", 4, Self::Ice),
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Blunt => "Blunt",
            Self::Fire => "Fire",
            Self::Ice => "Ice",
        }
    }
}

acacia_tree::enum_codec!(TreeDamage);

pub struct TextureAsset;
impl Resource for TextureAsset {}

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
    matrix: Mat4,
    maybe: Option<i32>,
    precise: f64,
    present: Option<i32>,
    range: RangeInt,
    rect: Rect,
    rectInt: RectInt,
    rotation: Quat,
    shortValue: i16,
    small: u8,
    speed: f32,
    texture: AssetRef<TextureAsset>,
    tiny: i8,
    title: Option<String>,
    unsignedCount: u32,
    ushortValue: u16,
    v2: Vec2,
    v2i: IVec2,
    v3: Vec3,
    v3i: IVec3,
    v4: Vec4,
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
            matrix: Mat4::IDENTITY,
            maybe: None,
            precise: 0.1,
            present: Some(4),
            range: RangeInt::new(5, 6),
            rect: Rect::new(1.0, 2.0, 3.0, 4.0),
            rectInt: RectInt::new(IVec2::new(1, 2), IVec2::new(3, 4)),
            rotation: Quat::IDENTITY,
            shortValue: -300,
            small: 200,
            speed: 1.5,
            texture: AssetRef::nil(),
            tiny: -3,
            title: Some(String::from("hero")),
            unsignedCount: 4_000_000_000,
            ushortValue: 60000,
            v2: Vec2::new(1.0, 2.0),
            v2i: IVec2::new(-1, 2),
            v3: Vec3::new(1.0, 2.0, 3.0),
            v3i: IVec3::new(1, -2, 3),
            v4: Vec4::new(1.0, 2.0, 3.0, 4.0),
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
        rectInt,
        rotation,
        shortValue,
        small,
        speed,
        texture,
        tiny,
        title,
        unsignedCount,
        ushortValue,
        v2,
        v2i,
        v3,
        v3i,
        v4,
    ]
);

/// The managed `TreeAction`.
#[derive(Debug, PartialEq)]
struct TreeAction {
    damageType: TreeDamage,
    name: String,
    power: i32,
}

impl Default for TreeAction {
    fn default() -> Self {
        Self {
            damageType: TreeDamage::Blunt,
            name: String::new(),
            power: 5,
        }
    }
}

tree_object!(
    TreeAction,
    "Acacia.Engine.Tests.TreeAction",
    [damageType, name, power]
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
        shortValue: i16::MIN,
        ushortValue: u16::MAX,
        count: i32::MIN,
        unsignedCount: u32::MAX,
        big: i64::MAX,
        huge: u64::MAX - 1,
        letter: 'é',
        speed: -0.25,
        title: Some(String::from("Inspécteur 世")),
        damage: TreeDamage::Ice,
        id: uuid("00112233-4455-6677-8899-aabbccddeeff"),
        v2: Vec2::new(-1.0, 0.5),
        rotation: Quat::from_xyzw(0.5, 0.5, 0.5, 0.5),
        matrix: Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0))
            * Mat4::from_scale(Vec3::splat(2.0)),
        color32: Color32::new(9, 8, 7, 6),
        rect: Rect::new(-1.0, -2.0, 5.0, 6.0),
        v2i: IVec2::new(i32::MIN, i32::MAX),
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
        ("damageType", "99 is not a declared TreeDamage value.")
    );
    let lenient: TreeAction = acacia_tree::read(&bytes, LoadMode::Lenient).expect("lenient");
    assert_eq!((lenient.damageType, lenient.power), (TreeDamage::Blunt, 5));
}

#[test]
fn an_unknown_key_fails_strict_and_is_ignored_lenient() {
    let bytes = fixture("unknown_key.invalid.aval");
    let error = acacia_tree::read::<TreeAction>(&bytes, LoadMode::Strict).expect_err("strict");
    assert_eq!((error.path(), error.detail()), ("bogus", "unknown key."));
    let lenient: TreeAction = acacia_tree::read(&bytes, LoadMode::Lenient).expect("lenient");
    assert_eq!((lenient.name.as_str(), lenient.power), ("jab", 2));
}
