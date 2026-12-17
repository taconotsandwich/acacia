use acacia_script_rs::script::script;
#[allow(unused_imports)]
use glam::{Quat, Vec2, Vec3, Vec4};

#[derive(Clone, Default)]
struct Widget;

#[script]
#[derive(Clone, Default)]
struct Invalid {
    #[field]
    value: Vec<Widget>,
}

fn main() {}
