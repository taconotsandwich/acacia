use acacia_script_rs::script::serializable;

#[serializable]
#[derive(Default)]
struct Hero {
    #[formerly_named("hp")]
    health: i32,
    #[formerly_named("health")]
    vigor: i32,
}

fn main() {}
