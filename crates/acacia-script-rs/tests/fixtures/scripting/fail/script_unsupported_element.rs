use acacia_script_rs::script::script;
#[allow(unused_imports)]
use acacia_core::{Quaternion, Vector2, Vector3, Vector4};

#[derive(Clone, Default)]
struct Widget;

#[script]
#[derive(Clone, Default)]
struct Invalid {
    #[field]
    value: Vec<Widget>,
}

fn main() {}
