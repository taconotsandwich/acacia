use acacia_script_rs::serializable;

#[serializable]
#[derive(Clone, Copy)]
enum Shape {
    Circle(f32),
    Square,
}

fn main() {}
