use acacia_derive::AcaciaSerialize;
use acacia_reflect::AcaciaSerialize;
use serde::Serialize;

#[derive(Serialize, AcaciaSerialize)]
struct Config {
    pub width: u32,
    pub height: u32,
}

fn assert_acacia_serialize<T: AcaciaSerialize>() {}

#[test]
fn config_implements_acacia_serialize() {
    assert_acacia_serialize::<Config>();
}

#[test]
fn config_serializes_to_json() {
    let c = Config {
        width: 1920,
        height: 1080,
    };
    let json = serde_json::to_string(&c).unwrap();
    assert!(json.contains("1920"));
    assert!(json.contains("1080"));
}

#[derive(Serialize, AcaciaSerialize)]
struct Empty {}

#[test]
fn empty_struct_implements_acacia_serialize() {
    assert_acacia_serialize::<Empty>();
}
