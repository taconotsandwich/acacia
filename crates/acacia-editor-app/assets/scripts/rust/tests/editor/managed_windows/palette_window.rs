use acacia_editor_rs::{editor_window, EditorGui, EditorWindow, EditorWindows, WindowHandle, ui::{UiEventId, UiEventPhase}};

#[derive(Default)]
struct Palette { applied: u32 }

#[editor_window(id = "fixture.palette", title = "Palette", category = "Tools", dock = "Right", instances = "Multiple", fields = [applied])]
impl EditorWindow for Palette {
    fn on_focus(&mut self, window: &WindowHandle) -> Result<(), String> { window.repaint() }
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        gui.load("assets/editor/Palette.html")?;
        gui.on_action("palette-apply", |window, gui, action| {
            if action.event.what() == (UiEventId::Click, UiEventPhase::End) {
                window.applied += 1;
                let presentation = gui.presentation()?;
                let status = presentation.find_element("palette-status")?.ok_or("Missing status element")?;
                let text = if window.applied == 1 { "applied".into() } else { format!("applied:{}", window.applied) };
                presentation.set_text(status, &text)?;
            }
            Ok(())
        })?;
        gui.on_action("palette-new", |_, _, action| {
            if action.event.what() == (UiEventId::Click, UiEventPhase::End) { EditorWindows::open_new::<Palette>()?; }
            Ok(())
        })
    }
}
