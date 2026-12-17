use acacia_script_rs::script::serializable;

#[serializable(name = "Game.Grid")]
#[derive(Default)]
struct Grid {
    cells: Option<Vec<Vec<f32>>>,
}

fn main() {}
