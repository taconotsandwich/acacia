use acacia_script_rs::script::data;
#[allow(unused_imports)]
use acacia_core::{Quaternion, Vector2, Vector3, Vector4};

#[derive(Clone, Default)]
struct Widget;

#[data]
#[derive(Clone, Default)]
struct Invalid {
    #[field]
    value: Vec<Widget>,
}

fn main() {}
