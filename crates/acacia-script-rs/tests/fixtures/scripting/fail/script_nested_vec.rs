use acacia_script_rs::script;
#[allow(unused_imports)]
use acacia_scripting_core::glam::{Quat, Vec2, Vec3, Vec4};

#[script]
#[derive(Clone, Default)]
struct Invalid {
    #[field]
    value: Vec<Vec<f32>>,
}

fn main() {}
