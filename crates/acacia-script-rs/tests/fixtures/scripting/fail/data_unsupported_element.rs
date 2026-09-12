use acacia_script_rs::data;
#[allow(unused_imports)]
use acacia_scripting_core::glam::{Quat, Vec2, Vec3, Vec4};

#[derive(Clone, Default)]
struct Widget;

#[data]
#[derive(Clone, Default)]
struct Invalid {
    #[field]
    value: Vec<Widget>,
}

fn main() {}
