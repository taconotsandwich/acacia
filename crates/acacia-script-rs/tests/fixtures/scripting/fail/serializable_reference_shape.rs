use acacia_script_rs::serializable;

#[serializable(reference)]
enum Ability {
    Dash { distance: f32 },
}

fn main() {}
