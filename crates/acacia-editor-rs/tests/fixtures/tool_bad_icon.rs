use acacia_editor_rs::{editor_tool, EditorTool};

#[derive(Default)]
struct Paint;
#[editor_tool("fixture.paint", icon = "package://Fixture/paint.png")]
impl EditorTool for Paint {}
fn main() {}
