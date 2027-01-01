//! What the timeline panel tests press and read.

use super::super::timeline::{add_clip, project_fixture, scale};
use super::*;
use acacia_core::{Entity, Vector2};
use acacia_editor::{
    presentation::timeline::TimelineSelection,
    state::{TimelineClipView, TimelinePanelView},
};

const FIELDS: &str = "timeline-fields";

pub(super) struct Panel {
    pub(super) app: App,
    pub(super) thread: SessionThread,
    pub(super) entity: acacia_core::Entity,
    pub(super) source: std::path::PathBuf,
    pub(super) _temp: tempfile::TempDir,
}

impl Panel {
    pub(super) fn new() -> Self {
        let (_temp, app, thread, entity, source) = project_fixture();
        Self {
            _temp,
            app,
            thread,
            entity,
            source,
        }
    }

    pub(super) fn finish(mut self) {
        self.app.shutdown().unwrap();
        self.thread.stop().unwrap();
    }

    pub(super) fn view(&self) -> TimelinePanelView {
        let snapshot = self.thread.handle().read().snapshot;
        snapshot.timeline_panel.clone().unwrap()
    }

    pub(super) fn selection(&self) -> TimelineSelection {
        let snapshot = self.thread.handle().read().snapshot;
        snapshot.timeline_selection.clone()
    }

    pub(super) fn preview_time(&self) -> Option<f32> {
        let snapshot = self.thread.handle().read().snapshot;
        snapshot.timeline_preview.as_ref().map(|preview| preview.time)
    }

    pub(super) fn clip(&self) -> TimelineClipView {
        let selection = self.selection();
        self.view()
            .clips
            .into_iter()
            .find(|clip| clip.track_id == selection.track && clip.id == selection.clip)
            .unwrap()
    }

    pub(super) fn key_times(&self) -> Vec<f64> {
        self.clip().keys.iter().map(|key| key.time).collect()
    }

    pub(super) fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.source).unwrap()
    }

    pub(super) fn document(&self) -> toml_edit::DocumentMut {
        String::from_utf8(self.bytes()).unwrap().parse().unwrap()
    }

    /// The slots the document declares, as `(id, kind)`.
    pub(super) fn slots(&self) -> Vec<(String, String)> {
        let document = self.document();
        document["bindings"]
            .as_array_of_tables()
            .unwrap()
            .iter()
            .map(|slot| {
                (
                    slot["id"].as_str().unwrap().to_owned(),
                    slot["kind"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    pub(super) fn element(&self, id: &str) -> Entity {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document
            .element_handle(&self.app.world, id)
            .unwrap_or_else(|| panic!("no element {id}"))
    }

    pub(super) fn row(&self, collection: &str, key: &str, id: &str) -> Entity {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document
            .collection_item_handle(
                &self.app.world,
                document.element_handle(&self.app.world, collection).unwrap(),
                &acacia_ui_mount::UISelectionKey::Text(key.into()),
                id,
            )
            .unwrap_or_else(|| panic!("no element {id} in row {key} of {collection}"))
    }

    pub(super) fn text_of(&self, element: Entity) -> String {
        let store = self.app.world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_text(&self.app.world, store.get(self.entity).unwrap(), element).unwrap()
    }

    pub(super) fn text(&self, id: &str) -> String {
        self.text_of(self.element(id))
    }

    pub(super) fn field(&self, row: &str) -> String {
        self.text_of(self.row(FIELDS, row, "timeline-field-value"))
    }

    pub(super) fn visible(&self, id: &str) -> bool {
        let store = self.app.world.resource::<UIDocumentStore>();
        !acacia_ui_mount::presentation_hidden(&self.app.world, store.get(self.entity).unwrap(), self.element(id))
            .unwrap()
    }

    pub(super) fn rect(&self, element: Entity) -> acacia_ui_api::UIElementRect {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui_mount::presentation_element_rect(&self.app.world, document, element).unwrap()
    }

    pub(super) fn centre(&self, element: Entity) -> [f32; 2] {
        let rect = self.rect(element);
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    }

    /// The details column scrolled to show `element`, and where the middle of it
    /// is then.
    pub(super) fn reveal(&mut self, element: Entity) -> [f32; 2] {
        let column = self.element("timeline-details");
        self.scroll(column, 0.0);
        let offset = self.rect(element).y - self.rect(column).y - 8.0;
        self.scroll(column, offset.max(0.0));
        self.centre(element)
    }

    pub(super) fn scroll(&mut self, column: Entity, offset: f32) {
        {
            let doc = acacia_ui_mount::engine::document_from_world(&mut self.app.world, self.entity);
            let element = doc.get_element(column).unwrap();
            element.set_scroll_offset(Vector2::new(0.0, offset)).unwrap();
        }
        run_until_idle(&mut self.app);
    }

    /// A click on something that does not scroll: the toolbar, a lane, a mark.
    pub(super) fn press(&mut self, id: &str) {
        let point = self.centre(self.element(id));
        click_at(&mut self.app, point);
    }

    pub(super) fn press_element(&mut self, element: Entity) {
        let point = self.centre(element);
        click_at(&mut self.app, point);
    }

    pub(super) fn press_row(&mut self, collection: &str, key: &str, id: &str) {
        let point = self.reveal(self.row(collection, key, id));
        click_at(&mut self.app, point);
    }

    /// Clicks into the field at `point`, replaces what it holds and presses Enter.
    pub(super) fn fill_at(&mut self, point: [f32; 2], value: &str) {
        click_at(&mut self.app, point);
        viewport::keys(&mut self.app, &[("End", true), ("End", false)]);
        viewport::keys(
            &mut self.app,
            &[
                ("ShiftLeft", true),
                ("Home", true),
                ("Home", false),
                ("ShiftLeft", false),
            ],
        );
        let mut frames = self.app.world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(value.into())),
        });
        self.app.update();
        self.app
            .world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        run_until_idle(&mut self.app);
        viewport::keys(&mut self.app, &[("Enter", true), ("Enter", false)]);
        run_until_idle(&mut self.app);
    }

    pub(super) fn fill(&mut self, id: &str, value: &str) {
        let point = self.centre(self.element(id));
        self.fill_at(point, value);
    }

    pub(super) fn fill_detail(&mut self, id: &str, value: &str) {
        let point = self.reveal(self.element(id));
        self.fill_at(point, value);
    }

    pub(super) fn fill_row(&mut self, collection: &str, key: &str, id: &str, value: &str) {
        let point = self.reveal(self.row(collection, key, id));
        self.fill_at(point, value);
    }

    pub(super) fn fill_field(&mut self, row: &str, value: &str) {
        self.fill_row(FIELDS, row, "timeline-field-value", value);
    }

    pub(super) fn next_choice(&mut self, row: &str) {
        self.press_row(FIELDS, row, "timeline-field-next");
    }

    fn first_toast(&self) -> Option<Entity> {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.entity).unwrap();
        let toasts = acacia_ui_mount::presentation_collection(
            document,
            acacia_ui_api::UICollectionId::from_name("notifications"),
        )
        .unwrap();
        let row = toasts.first()?;
        document.collection_item_handle(
            &self.app.world,
            document.element_handle(&self.app.world, "notifications").unwrap(),
            &row.key,
            "notification",
        )
    }

    /// Presses each toast away. They rise over the bottom of the details column,
    /// where a press dismisses them and reaches nothing underneath.
    pub(super) fn dismiss_toasts(&mut self) {
        while let Some(toast) = self.first_toast() {
            self.press_element(toast);
        }
    }

    /// A new track of the type the toolbar names, and a selected clip on it.
    pub(super) fn add_first_clip(&mut self) {
        add_clip(&mut self.app, self.entity);
        self.select_last_clip();
    }

    pub(super) fn select_last_clip(&mut self) {
        let view = self.view();
        let clip = view.clips.last().unwrap();
        let key = format!("{}:{}{}", clip.track_id.len(), clip.track_id, clip.id);
        self.press_element(self.row("timeline-clips", &key, "timeline-clip-body"));
    }

    /// Where a press on the ruler means `time`.
    pub(super) fn ruler_point(&self, time: f32) -> [f32; 2] {
        let ruler = self.rect(self.element("timeline-ruler"));
        let scrub = self.rect(self.element("timeline-scrub"));
        [
            ruler.x + 186.0 + time * scale(&self.app, self.entity),
            scrub.y + scrub.height.get() / 2.0,
        ]
    }

    pub(super) fn scrub(&mut self, time: f32) {
        let point = self.ruler_point(time);
        click_at(&mut self.app, point);
    }

    /// Press `element` and hold it `seconds` along the ruler. Returns where the
    /// pointer is, for the release.
    pub(super) fn hold_drag(&mut self, element: Entity, seconds: f32) -> [f32; 2] {
        let start = self.centre(element);
        let end = [start[0] + seconds * scale(&self.app, self.entity), start[1]];
        pointer_frame(&mut self.app, start, true);
        pointer_frame(&mut self.app, end, true);
        run_until_idle(&mut self.app);
        end
    }

    pub(super) fn release(&mut self, at: [f32; 2]) {
        pointer_frame(&mut self.app, at, false);
        run_until_idle(&mut self.app);
    }

    pub(super) fn undo(&mut self) {
        self.thread.handle().command(|session| session.undo()).unwrap();
        run_until_idle(&mut self.app);
    }

    /// The horizontal middle of `element` sits on `time` of the ruler, so a mark
    /// is drawn where its key plays. A mark is a 7 px square turned 45 degrees,
    /// so its box is the square's diagonal wide.
    pub(super) fn assert_on_ruler(&self, element: Entity, time: f32) {
        let rect = self.rect(element);
        let diagonal = 7.0 * std::f32::consts::SQRT_2;
        assert!(
            (rect.width.get() - diagonal).abs() < 0.01,
            "a mark keeps its own size: {}",
            rect.width.get()
        );
        let middle = rect.x + rect.width.get() / 2.0;
        let expected = self.ruler_point(time)[0];
        assert!((middle - expected).abs() < 1.0, "{middle} {expected}");
    }
}
