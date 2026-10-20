use acacia_editor_rs::{custom_field_drawer, FieldDrawer};

#[derive(Default)]
struct First;
#[custom_field_drawer("script://Rust/attributes::Range")]
impl FieldDrawer for First {}

#[derive(Default)]
struct Second;
#[custom_field_drawer("script://Rust/attributes::Range")]
impl FieldDrawer for Second {}

fn main() {}
