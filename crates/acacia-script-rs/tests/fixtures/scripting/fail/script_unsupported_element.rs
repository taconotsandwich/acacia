use acacia_script_rs::script;
#[allow(unused_imports)]
use acacia_scripting_core::glam::{Quat, Vec2, Vec3, Vec4};

#[derive(Clone, Default)]
struct Widget;

#[script]
#[derive(Clone, Default)]
struct Invalid {
    #[field]
    value: Vec<Widget>,
}

fn main() {}
