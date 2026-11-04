//! Event instrument authoring in the running editor.

use crate::audio_documents::{AUDIO_WINDOW, Documents, EVENT_PATH};
use crate::{managed_session_turn, pointer_frame, run_until_idle, type_field};
use acacia_ui::UiDocumentStore;

#[path = "audio_event/blend.rs"]
mod blend;
#[path = "audio_event/instrument.rs"]
mod instrument;
#[path = "audio_event/sequence.rs"]
mod sequence;
#[path = "audio_event/switch.rs"]
mod switch;
#[path = "audio_event/variants.rs"]
mod variants;
#[path = "audio_event/virtualization.rs"]
mod virtualization;

const STATUS: &str = "audio-doc-status";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const SAVE: &str = "audio-doc-save";
const UNDO: &str = "audio-doc-undo";
const NEXT_PANEL: &str = "audio-doc-next-panel";

/// What the shared driver keeps to itself, over its public surface.
trait Author {
    fn disk(&self, path: &str) -> String;
    fn write_project_file(&self, path: &str, text: &str);
    fn canvas(&self, id: &str) -> Option<acacia_core::Entity>;
    fn has(&self, id: &str) -> bool;
    fn center(&self, id: &str) -> [f32; 2];
    fn type_into(&mut self, id: &str, value: &str);
    fn click(&mut self, id: &str);
    fn open_asset(&mut self, path: &str);
    fn open_panel(&mut self, landmark: &str);
    fn settle_status(&mut self, status: &str);
    fn settle_diagnostic(&mut self, part: &str);
}

impl Author for Documents {
    fn disk(&self, path: &str) -> String {
        std::fs::read_to_string(self.project.path().join(path)).unwrap()
    }

    fn write_project_file(&self, path: &str, text: &str) {
        std::fs::write(self.project.path().join(path), text).unwrap();
    }

    fn canvas(&self, id: &str) -> Option<acacia_core::Entity> {
        self.app
            .world
            .resource::<UiDocumentStore>()
            .iter()
            .find(|(_, document)| document.element_handle(id).is_some())
            .map(|(canvas, _)| *canvas)
    }

    fn has(&self, id: &str) -> bool {
        self.canvas(id).is_some()
    }

    fn type_into(&mut self, id: &str, value: &str) {
        let what = format!("{id} is shown");
        self.settle(&what, |editor| editor.has(id));
        let canvas = self.canvas(id).unwrap();
        let source = {
            let store = self.app.world.resource::<UiDocumentStore>();
            let document = store.get(canvas).unwrap();
            let element = document.element_handle(id).unwrap();
            acacia_ui::UiActionSource::new(document, document.resolve(element).unwrap())
        };
        type_field(&mut self.app, canvas, &source, value);
    }

    fn center(&self, id: &str) -> [f32; 2] {
        let canvas = self.canvas(id).unwrap();
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let element = document.element_handle(id).unwrap();
        let rect =
            acacia_ui::presentation_element_rect(&self.app.world, document, element).unwrap();
        assert!(
            rect.width.get() > 0.0 && rect.height.get() > 0.0,
            "{id} has no size to click"
        );
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    }

    fn click(&mut self, id: &str) {
        let what = format!("{id} is shown");
        self.settle(&what, |editor| editor.has(id));
        let center = self.center(id);
        pointer_frame(&mut self.app, center, true);
        pointer_frame(&mut self.app, center, false);
        run_until_idle(&mut self.app);
    }

    fn open_asset(&mut self, path: &str) {
        let owned = path.to_string();
        let opened = self
            .thread
            .handle()
            .with_services(move |services| {
                let asset = services
                    .session()
                    .borrow()
                    .snapshot()
                    .assets
                    .iter()
                    .find(|asset| asset.path == owned)
                    .cloned()
                    .ok_or_else(|| format!("no asset at {owned}"))?;
                services.open_asset_in_extension_window(&asset)
            })
            .unwrap();
        assert_eq!(opened, Ok(true), "the window takes {path}");
        run_until_idle(&mut self.app);
    }

    /// Step through the document's panels to the one that has `landmark`.
    fn open_panel(&mut self, landmark: &str) {
        self.settle("a document panel shows", |editor| editor.has(NEXT_PANEL));
        for _ in 0..32 {
            if self.has(landmark) {
                return;
            }
            let title = self.shown("audio-doc-title");
            self.click(NEXT_PANEL);
            self.settle("the next panel shows", |editor| {
                editor.has(landmark)
                    || editor.has(NEXT_PANEL) && editor.shown("audio-doc-title") != title
            });
        }
        panic!("no panel of this document has {landmark}");
    }

    fn settle_status(&mut self, status: &str) {
        let what = format!("the status reads {status}");
        self.settle(&what, |editor| editor.shown(STATUS) == status);
    }

    fn settle_diagnostic(&mut self, part: &str) {
        let what = format!("a diagnostic says {part}");
        self.settle(&what, |editor| editor.shown(DIAGNOSTICS).contains(part));
    }
}

/// The package's window with the footstep event open on the panel of `landmark`.
fn open_event(landmark: &str) -> Documents {
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.open_asset(EVENT_PATH);
    editor.open_panel(landmark);
    editor
}
