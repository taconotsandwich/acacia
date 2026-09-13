use acacia_script_rs::data;

#[data]
#[derive(Default)]
struct Invalid {
    #[field]
    __acacia: f32,
}

fn main() {}
