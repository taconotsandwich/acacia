use acacia_script_rs::script::serializable;

#[serializable(name = "Game.Dash")]
#[derive(Default)]
struct Dash {
    distance: f32,
}

#[serializable(name = "Game.Blink", formerly_named("Old.Dash"))]
#[derive(Default)]
struct Blink {
    range: f32,
}

#[serializable(reference)]
enum Ability {
    Dash(Dash),
    Blink(Blink),
}

fn main() {}
