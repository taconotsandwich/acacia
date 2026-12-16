use acacia_script_rs::script::data;
#[allow(unused_imports)]
use glam::{Quat, Vec2, Vec3, Vec4};

#[data]
#[derive(Clone, Default)]
struct Invalid {
    #[field]
    value: Vec<Vec<f32>>,
}

fn main() {}
