use acacia_editor_rs::{
    EditorGui, EditorWindow, EditorWindows, WindowHandle, editor_window,
    ui::{UIEventId, UIEventPhase},
};

#[derive(Default)]
struct Palette {
    applied: u32,
    gui: Option<EditorGui<Palette>>,
}

#[editor_window(id = "fixture.palette", title = "Palette", category = "Tools", dock = "Right", instances = "Multiple", opens = [("PaletteSwatch", "acaciadata", 0)], fields = [applied])]
impl EditorWindow for Palette {
    fn on_focus(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window.repaint()?;
        Ok(())
    }
    fn on_asset_opened(
        &mut self,
        window: &WindowHandle,
        asset: &str,
        path: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let gui = self.gui.as_ref().ok_or("The palette has no GUI")?;
        gui.load(&path.replace(".acaciadata", ".html"))?;
        window.repaint()?;
        if let Some(presentation) = gui.presentation()? {
            let status = presentation
                .find_element("swatch-status")?
                .ok_or("Missing swatch status element")?;
            presentation.set_text(status, &format!("{asset} {path}"))?;
        }
        Ok(())
    }
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        gui.load("assets/editor/Palette.html")?;
        gui.on_action("palette-apply", |window, gui, action| {
            if action.event.what() == (UIEventId::Click, UIEventPhase::End) {
                window.applied += 1;
                let presentation = gui.presentation()?.ok_or("The editor UI canvas is not mounted")?;
                let status = presentation
                    .find_element("palette-status")?
                    .ok_or("Missing status element")?;
                let text = if window.applied == 1 {
                    "applied".into()
                } else {
                    format!("applied:{}", window.applied)
                };
                presentation.set_text(status, &text)?;
            }
            Ok(())
        })?;
        gui.on_action("palette-new", |_, _, action| {
            if action.event.what() == (UIEventId::Click, UIEventPhase::End) {
                EditorWindows::open_new::<Palette>()?;
            }
            Ok(())
        })?;
        Ok(())
    }
}
