use acacia_editor_rs::{field_drawer, FieldDrawer};
use acacia_script_rs::script::inspector_attribute;

#[inspector_attribute]
struct Range;
type Alias = Range;

#[derive(Default)]
struct First;
#[field_drawer(Range)]
impl FieldDrawer for First {}

#[derive(Default)]
struct Second;
#[field_drawer(Alias)]
impl FieldDrawer for Second {}

fn main() {}
