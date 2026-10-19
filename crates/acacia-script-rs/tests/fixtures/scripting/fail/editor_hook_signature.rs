use acacia_script_rs::editor::{menu_item, on_code_loaded, on_exiting_play_mode};

#[on_code_loaded]
fn loaded(value: u32) -> u32 {
    value
}

#[on_exiting_play_mode]
fn generic<T>() {}

#[menu_item("Tools")]
fn no_root() {}

fn main() {}
