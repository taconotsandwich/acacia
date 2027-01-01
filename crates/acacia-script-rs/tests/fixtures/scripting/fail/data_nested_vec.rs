use acacia_script_rs::script::data;
#[allow(unused_imports)]
use acacia_core::{Quaternion, Vector2, Vector3, Vector4};

#[data]
#[derive(Clone, Default)]
struct Invalid {
    #[field]
    value: Vec<Vec<f32>>,
}

fn main() {}
