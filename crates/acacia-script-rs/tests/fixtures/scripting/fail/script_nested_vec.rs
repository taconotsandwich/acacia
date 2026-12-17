use acacia_script_rs::script::script;
#[allow(unused_imports)]
use glam::{Quat, Vec2, Vec3, Vec4};

#[script]
#[derive(Clone, Default)]
struct Invalid {
    #[field]
    value: Vec<Vec<f32>>,
}

fn main() {}
