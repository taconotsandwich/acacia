#![no_std]
use acacia_script_rs::script::inspector_attribute;
#[inspector_attribute]
pub struct Missing;
#[inspector_attribute]
pub struct RangeSlider { pub max: f32, pub label: &'static str, pub snap: bool }
#[inspector_attribute]
pub struct Alternate;
