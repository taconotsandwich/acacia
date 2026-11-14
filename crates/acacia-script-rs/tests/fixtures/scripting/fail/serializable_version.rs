use acacia_script_rs::serializable;

#[serializable(name = "Game.Hero", version = 0)]
#[derive(Default)]
struct Hero {
    health: i32,
}

fn main() {}
