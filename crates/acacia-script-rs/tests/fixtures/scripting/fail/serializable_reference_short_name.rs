use acacia_script_rs::script::serializable;

#[serializable(name = "Game.Fire.Dash")]
#[derive(Default)]
struct FireDash {
    distance: f32,
}

#[serializable(name = "Game.Ice.Dash")]
#[derive(Default)]
struct IceDash {
    distance: f32,
}

#[serializable(reference)]
enum Ability {
    Fire(FireDash),
    Ice(IceDash),
}

fn main() {}
