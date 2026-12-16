use acacia_script_rs::script::data;

#[data]
#[derive(Default)]
struct Invalid {
    #[field = "speed"]
    value: f32,
}

fn main() {}
