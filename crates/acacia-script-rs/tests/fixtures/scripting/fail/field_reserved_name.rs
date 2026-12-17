use acacia_script_rs::script::data;

#[data]
#[derive(Default)]
struct Invalid {
    #[field]
    __acacia: f32,
}

fn main() {}
