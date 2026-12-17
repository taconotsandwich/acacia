use acacia_script_rs::script::data;
#[allow(unused_imports)]
use glam::{Quat, Vec2, Vec3, Vec4};

#[derive(Clone, Default)]
struct Widget;

#[data]
#[derive(Clone, Default)]
struct Invalid {
    #[field]
    value: Vec<Widget>,
}

fn main() {}
