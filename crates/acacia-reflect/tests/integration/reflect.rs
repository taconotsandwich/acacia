use acacia_derive::Reflect;
use acacia_reflect::Reflect;

#[derive(Reflect)]
struct Simple {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[test]
fn type_info_name() {
    let info = Simple::type_info();
    assert_eq!(info.name, "Simple");
}

#[test]
fn type_info_field_count() {
    let info = Simple::type_info();
    assert_eq!(info.fields.len(), 3);
}

#[test]
fn type_info_field_names() {
    let info = Simple::type_info();
    assert_eq!(info.fields[0].name, "x");
    assert_eq!(info.fields[1].name, "y");
    assert_eq!(info.fields[2].name, "z");
}

#[test]
fn type_info_field_type_ids() {
    let info = Simple::type_info();
    for field in info.fields {
        assert_eq!(field.type_id, std::any::TypeId::of::<f32>());
    }
}

#[test]
fn field_access_returns_some_for_existing() {
    let s = Simple {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    assert!(s.field("x").is_some());
    assert!(s.field("y").is_some());
    assert!(s.field("z").is_some());
}

#[test]
fn field_access_returns_none_for_missing() {
    let s = Simple {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    assert!(s.field("w").is_none());
    assert!(s.field("").is_none());
}

#[test]
fn field_type_name_is_f32() {
    let s = Simple {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    assert_eq!(s.field("x").unwrap().type_name(), "f32");
}

#[test]
fn field_mut_allows_mutation() {
    let mut s = Simple {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };

    let y = s.field_mut("y").unwrap();
    let y_ptr = y as *mut dyn Reflect as *mut f32;
    unsafe { *y_ptr = 99.0 };

    assert_eq!(s.y, 99.0);
}

#[test]
fn type_name_matches_std() {
    let s = Simple {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    assert_eq!(s.type_name(), std::any::type_name::<Simple>());
}

#[derive(Reflect)]
struct MixedTypes {
    pub count: u32,
    pub name: String,
    pub flag: bool,
}

#[test]
fn mixed_types_field_count() {
    let info = MixedTypes::type_info();
    assert_eq!(info.fields.len(), 3);
}

#[test]
fn mixed_types_field_access() {
    let m = MixedTypes {
        count: 42,
        name: "hello".to_string(),
        flag: true,
    };
    assert!(m.field("count").is_some());
    assert!(m.field("name").is_some());
    assert!(m.field("flag").is_some());
}
