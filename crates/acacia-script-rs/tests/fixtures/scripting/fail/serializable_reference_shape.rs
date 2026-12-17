use acacia_script_rs::script::serializable;

#[serializable(reference)]
enum Ability {
    Dash { distance: f32 },
}

fn main() {}
