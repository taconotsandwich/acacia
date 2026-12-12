use acacia_ecs::Component;

struct Undeclared;

impl Component for Undeclared {
    fn name() -> &'static str {
        "Undeclared"
    }
}

fn main() {}
