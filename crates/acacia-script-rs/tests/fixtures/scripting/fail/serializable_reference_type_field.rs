use acacia_script_rs::script::serializable;

#[serializable(name = "Game.Dash")]
#[derive(Default)]
struct Dash {
    r#type: String,
}

#[serializable(reference)]
enum Ability {
    Dash(Dash),
}

fn main() {}
