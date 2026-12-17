use acacia_script_rs::script::serializable;

#[serializable]
#[derive(Clone, Copy)]
enum Shape {
    Circle(f32),
    Square,
}

fn main() {}
