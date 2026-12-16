use acacia_editor_rs::{field_drawer, FieldDrawer};
use acacia_script_rs::script::inspector_attribute;

#[inspector_attribute]
struct Range;
type Alias = Range;

#[derive(Default)]
struct Drawer;
#[field_drawer(Alias)]
impl FieldDrawer for Drawer {}

fn main() {}
