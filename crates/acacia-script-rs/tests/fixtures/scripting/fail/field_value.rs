use acacia_script_rs::data;

#[data]
#[derive(Default)]
struct Invalid {
    #[field = "speed"]
    value: f32,
}

fn main() {}
