use acacia_script_rs::script::script;

#[script]
#[derive(Clone, Default)]
struct Invalid {
    #[field(rename = "speed")]
    value: f32,
}

fn main() {}
