use acacia_editor_rs::{
    CodeLoadReason, CodeUnloadReason, menu_item, on_code_loaded, on_code_unloading, on_exiting_play_mode,
};

#[on_code_loaded]
fn loaded(value: u32) -> u32 {
    value
}

#[on_code_loaded]
fn wrong_load_reason(_reason: CodeUnloadReason) {}

#[on_code_unloading]
fn wrong_unload_reason(_reason: CodeLoadReason) {}

#[on_exiting_play_mode]
fn play_with_reason(_reason: CodeLoadReason) {}

#[on_exiting_play_mode]
fn generic<T>() {}

#[menu_item("Tools")]
fn no_root() {}

fn main() {}
