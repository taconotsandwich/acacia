use acacia_script_rs::serializable;

#[serializable(name = "Game.Grid")]
#[derive(Default)]
struct Grid {
    cells: Option<Vec<Vec<f32>>>,
}

fn main() {}
