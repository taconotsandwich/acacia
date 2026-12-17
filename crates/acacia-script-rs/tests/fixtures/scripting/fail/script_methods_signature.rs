use acacia_script_rs::script::{script, script_methods};

#[script]
#[derive(Clone, Default)]
struct Valve {
    open: bool,
}

#[script_methods]
impl Valve {
    fn set(&mut self, open: bool) {
        self.open = open;
    }
}

#[script]
#[derive(Clone, Default)]
struct Pump {
    speed: f32,
}

#[script_methods]
impl Pump {
    fn speed(&self) -> f32 {
        self.speed
    }
}

#[script]
#[derive(Clone, Default)]
struct Gate {
    shut: bool,
}

#[script_methods]
impl Gate {}

#[script_methods(fast)]
impl Valve {}

fn main() {}
