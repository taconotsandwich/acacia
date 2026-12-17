use acacia_script_rs::script::serializable;

#[serializable(name = "Game.Hero", version = -1)]
#[derive(Default)]
struct Hero {
    health: i32,
}

fn main() {}
