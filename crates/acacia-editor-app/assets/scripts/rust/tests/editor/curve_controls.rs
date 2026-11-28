//! A curve control in a real window: pointer frames drive handles the document
//! lays out, and each proof reads back the file the control's commit wrote, the
//! undo stack, and the line the mounted document draws.

use super::window_fixture::{Backend, WindowEditor, WindowPlugin, open_plugin_window};
use super::*;
use acacia_editor::state::AssetLifecycleState;
use acacia_ui_api::UiBindingId;
use acacia_ui_mount::{UiBindingValue, presentation_binding, presentation_visible};

const PLUGIN: WindowPlugin<'static> = WindowPlugin {
    window: "fixture.curve",
    document_path: "assets/editor/Curve.html",
    document: include_str!("curve_controls/Curve.html"),
    managed_source: "",
    rust_source: include_str!("curve_controls/curve_window.rs"),
    rust_dependencies: &["acacia-animation3d", "acacia-ui-style"],
};

const POINT: &str = "curve-point-1";
const DOCUMENT: &str = "assets/editor/curve.txt";

fn near(left: [f32; 2], right: [f32; 2]) -> bool {
    (left[0] - right[0]).abs() < 0.5 && (left[1] - right[1]).abs() < 0.5
}

struct Curve {
    editor: WindowEditor,
}

impl Curve {
    fn open() -> Self {
        let editor = open_plugin_window(Backend::Rust, &PLUGIN, "curve-surface");
        // The window presents from `on_update`, which only session frames run.
        editor.thread.handle().run_frames(
            std::time::Duration::from_millis(2),
            std::task::Waker::noop().clone(),
        );
        let mut curve = Self { editor };
        curve.settle("the control presents its curve", |curve| {
            curve.shown(POINT) && !curve.line().is_empty()
        });
        // The window seeds its document after the project's import, so only
        // the watcher's background import makes it an asset. A gesture that
        // commits before then records history without the document, and once
        // undo puts the seed back, the watcher's import of it strands the redo.
        curve.settle("the window's document is imported", Self::imported);
        curve
    }

    fn imported(&self) -> bool {
        self.editor
            .thread
            .handle()
            .with_services(|services| {
                let session = services.session().borrow();
                Ok::<_, String>(session.snapshot().assets.iter().any(|asset| {
                    asset.path == DOCUMENT && asset.lifecycle_state == AssetLifecycleState::Imported
                }))
            })
            .unwrap()
            .unwrap()
    }

    /// Run frames until `done`: window updates arrive on the plugin's clock.
    fn settle(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let start = std::time::Instant::now();
        while !done(self) {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(20),
                "{what}: file {:?}, undo {:?}, console {:?}",
                self.text(),
                self.label(),
                self.editor.thread.handle().read().snapshot.console_entries
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
            run_until_idle(&mut self.editor.app);
        }
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.editor.project().join(DOCUMENT)).unwrap_or_default()
    }

    fn label(&self) -> String {
        self.editor
            .thread
            .handle()
            .read()
            .snapshot
            .undo_label
            .clone()
    }

    fn line(&self) -> String {
        match self
            .editor
            .read(|document| presentation_binding(document, UiBindingId::from_name("curve-line")))
        {
            Ok(Some(UiBindingValue::Text(path))) => path.to_string(),
            _ => String::new(),
        }
    }

    fn shown(&self, id: &str) -> bool {
        self.editor
            .read(|document| presentation_visible(document, self.editor.element(id)))
            .unwrap()
    }

    /// Where a handle centers on the surface.
    fn local(&self, id: &str) -> [f32; 2] {
        let [x, y] = self.editor.center(id);
        let surface = self.editor.rect("curve-surface");
        [x - surface.x, y - surface.y]
    }

    fn pointer(&mut self, at: [f32; 2], pressed: bool) {
        pointer_frame(&mut self.editor.app, at, pressed);
        run_until_idle(&mut self.editor.app);
    }

    /// Press at `from`, travel `by` in five moves, and stay pressed.
    fn drag(&mut self, from: [f32; 2], by: [f32; 2]) -> [f32; 2] {
        self.pointer(from, true);
        for step in 1..=5 {
            let part = step as f32 / 5.0;
            self.pointer([from[0] + by[0] * part, from[1] + by[1] * part], true);
        }
        [from[0] + by[0], from[1] + by[1]]
    }

    fn press_and_release_handle(&mut self, id: &str) {
        let at = self.editor.center(id);
        self.pointer(at, true);
        self.pointer(at, false);
    }

    fn keys(&mut self, key: &str) {
        viewport::keys(&mut self.editor.app, &[(key, true), (key, false)]);
    }

    fn undo(&mut self) {
        let thread = self.editor.thread.handle();
        thread.command(|session| session.undo()).unwrap();
        run_until_idle(&mut self.editor.app);
    }

    fn redo(&mut self) {
        let thread = self.editor.thread.handle();
        thread.command(|session| session.redo()).unwrap();
        run_until_idle(&mut self.editor.app);
    }

    /// The file on disk reaches the control on the window's next update.
    fn settle_on_document(&mut self, what: &str, expected: &str) {
        self.settle(what, |curve| curve.text() == expected);
    }
}

#[test]
fn a_curve_window_edits_its_document_one_gesture_at_a_time() {
    let _turn = managed_session_turn();
    let mut curve = Curve::open();
    one_drag_is_one_undo_entry(&mut curve);
    escape_restores_the_previous_curve(&mut curve);
    a_press_without_travel_writes_nothing(&mut curve);
    display_zoom_does_not_change_values(&mut curve);
    inserting_and_deleting_are_one_entry_each(&mut curve);
    edited_curves_sample_as_the_runtime_does(&mut curve);
    curve.editor.stop();
}

fn one_drag_is_one_undo_entry(curve: &mut Curve) {
    let seed = curve.text();
    assert_eq!(seed, "Linear\n0 0\n2 0.25\n4 0\n");
    let before = curve.label();
    let line = curve.line();
    assert!(
        near(curve.local(POINT), [200.0, 75.0]),
        "{:?}",
        curve.local(POINT)
    );

    let from = curve.editor.center(POINT);
    let to = curve.drag(from, [50.0, -25.0]);
    assert!(
        near(curve.local(POINT), [250.0, 50.0]),
        "{:?}",
        curve.local(POINT)
    );
    assert_ne!(curve.line(), line, "the line previews the gesture");
    assert_eq!(curve.text(), seed, "a preview writes nothing");
    assert_eq!(curve.label(), before, "a preview adds no entry");

    curve.pointer(to, false);
    curve.settle("the release commits", |curve| {
        curve.label() == "Move Curve Point"
    });
    assert_eq!(curve.text(), "Linear\n0 0\n2.5 0.5\n4 0\n");
    let moved = curve.line();

    curve.undo();
    curve.settle("the control follows the undo", |curve| curve.line() == line);
    assert_eq!(curve.text(), seed, "one undo takes the whole drag back");
    assert_eq!(curve.label(), before, "the drag was one entry");
    assert!(near(curve.local(POINT), [200.0, 75.0]));

    curve.redo();
    curve.settle("the control follows the redo", |curve| {
        curve.line() == moved
    });
    assert_eq!(curve.label(), "Move Curve Point");
    curve.undo();
    curve.settle("back to the seed", |curve| curve.line() == line);
}

fn escape_restores_the_previous_curve(curve: &mut Curve) {
    let seed = curve.text();
    let before = curve.label();
    let line = curve.line();
    let home = curve.local(POINT);

    let from = curve.editor.center(POINT);
    let to = curve.drag(from, [50.0, -25.0]);
    assert!(near(curve.local(POINT), [250.0, 50.0]));

    curve.keys("Escape");
    assert_eq!(curve.line(), line, "Escape restores the line");
    assert!(near(curve.local(POINT), home), "and the handle");
    assert_eq!(curve.text(), seed);

    // The button is still down: what is left of the gesture does nothing.
    curve.pointer([to[0] + 30.0, to[1]], true);
    assert_eq!(curve.line(), line, "a cancelled gesture stops following");
    curve.pointer([to[0] + 30.0, to[1]], false);
    assert_eq!(curve.line(), line);
    assert_eq!(curve.text(), seed, "the release writes nothing");
    assert_eq!(curve.label(), before, "and adds no entry");
}

fn a_press_without_travel_writes_nothing(curve: &mut Curve) {
    let seed = curve.text();
    let before = curve.label();
    // 0.25 lies between the grid's tenths: a press must not land it on one.
    curve.press_and_release_handle(POINT);
    assert_eq!(curve.text(), seed);
    assert_eq!(curve.label(), before);
    assert_eq!(
        curve.editor.read(|document| presentation_binding(
            document,
            UiBindingId::from_name("curve-readout")
        )),
        Ok(Some(UiBindingValue::Text("2.000 s, 0.250 ".into()))),
        "the press selected the point"
    );
}

fn display_zoom_does_not_change_values(curve: &mut Curve) {
    let seed = curve.text();
    let before = curve.label();
    let whole = curve.line();

    curve.editor.click("curve-zoom-in");
    curve.settle("the zoom reaches the handle", |curve| {
        near(curve.local(POINT), [200.0, 50.0])
    });
    assert_ne!(curve.line(), whole, "the line shows the narrower view");
    assert_eq!(curve.text(), seed, "zooming writes nothing");
    assert_eq!(curve.label(), before, "and adds no entry");

    // Fifty pixels were half a second across the whole range; here a quarter.
    let from = curve.editor.center(POINT);
    let to = curve.drag(from, [50.0, 0.0]);
    curve.pointer(to, false);
    curve.settle("the zoomed drag commits", |curve| {
        curve.label() == "Move Curve Point"
    });
    assert_eq!(curve.text(), "Linear\n0 0\n2.25 0.25\n4 0\n");
    curve.undo();
    curve.settle_on_document("the zoomed drag undoes", &seed);
    curve.settle("the handle follows", |curve| {
        near(curve.local(POINT), [200.0, 50.0])
    });

    // Dragging the surface slides what shows, and reaches no value either.
    let surface = curve.editor.rect("curve-surface");
    let grab = [surface.x + 20.0, surface.y + 20.0];
    let to = curve.drag(grab, [30.0, 0.0]);
    curve.pointer(to, false);
    curve.settle("the pan reaches the handle", |curve| {
        near(curve.local(POINT), [230.0, 50.0])
    });
    assert_eq!(curve.text(), seed, "panning writes nothing");
    assert_eq!(curve.label(), before, "and adds no entry");

    curve.editor.click("curve-zoom-out");
    curve.settle("the whole curve shows again", |curve| curve.line() == whole);
    assert_eq!(curve.text(), seed);
    assert_eq!(curve.label(), before);
}

fn inserting_and_deleting_are_one_entry_each(curve: &mut Curve) {
    let seed = curve.text();
    let before = curve.label();
    let line = curve.line();
    assert!(curve.shown("curve-insert-0"));
    assert!(
        !curve.shown("curve-point-3"),
        "the pool holds spare handles"
    );

    let from = curve.editor.center("curve-insert-0");
    let to = curve.drag(from, [0.0, -30.0]);
    assert!(curve.shown("curve-point-3"), "the new point has a handle");
    assert_eq!(curve.text(), seed, "insertion previews too");
    curve.pointer(to, false);
    curve.settle("the insertion commits", |curve| {
        curve.label() == "Add Curve Point"
    });
    let inserted = "Linear\n0 0\n1 0.4\n2 0.25\n4 0\n";
    assert_eq!(curve.text(), inserted);

    curve.keys("Delete");
    curve.settle("the deletion commits", |curve| {
        curve.label() == "Delete Curve Point"
    });
    assert_eq!(curve.text(), seed);
    curve.settle("the handle returns to the pool", |curve| {
        !curve.shown("curve-point-3")
    });

    curve.undo();
    curve.settle_on_document("the deletion undoes", inserted);
    curve.undo();
    curve.settle_on_document("the insertion undoes", &seed);
    assert_eq!(curve.label(), before, "each gesture was one entry");
    curve.settle("the line is back", |curve| curve.line() == line);

    // A cancelled insertion leaves nothing behind either.
    let from = curve.editor.center("curve-insert-0");
    let to = curve.drag(from, [0.0, -30.0]);
    curve.keys("Escape");
    assert_eq!(curve.line(), line);
    assert!(!curve.shown("curve-point-3"));
    curve.pointer(to, false);
    assert_eq!(curve.text(), seed);
    assert_eq!(curve.label(), before);
}

/// Every column the document draws holds what the runtime's own curve, rebuilt
/// from nothing but the written file, evaluates there.
fn assert_line_samples_as_the_runtime(curve: &mut Curve) {
    let samples = curve
        .editor
        .project()
        .join("assets/editor/curve.samples.txt");
    let _ = std::fs::remove_file(&samples);
    curve.editor.click("curve-probe");
    curve.settle("the probe writes its samples", |_| samples.exists());
    let samples: Vec<f32> = std::fs::read_to_string(samples)
        .unwrap()
        .lines()
        .map(|line| line.parse().unwrap())
        .collect();
    assert_eq!(samples.len(), 201);

    let line = curve.line();
    let words: Vec<&str> = line.split_whitespace().collect();
    let mut columns = 0;
    for vertex in words.chunks(3) {
        let (px, py): (f32, f32) = (vertex[1].parse().unwrap(), vertex[2].parse().unwrap());
        let column = px / 2.0;
        if column.fract() != 0.0 {
            continue;
        }
        let expected = (1.0 - samples[column as usize]) * 100.0;
        assert!(
            (py - expected).abs() < 0.02,
            "column {column} draws {py} where the runtime gives {expected}: {:?}",
            curve.text()
        );
        columns += 1;
    }
    assert!(columns >= 201, "{columns} columns compared");
}

fn edited_curves_sample_as_the_runtime_does(curve: &mut Curve) {
    let from = curve.editor.center(POINT);
    let to = curve.drag(from, [50.0, -25.0]);
    curve.pointer(to, false);
    curve.settle("the drag commits", |curve| curve.text().contains("2.5 0.5"));
    assert_line_samples_as_the_runtime(curve);

    let linear = curve.line();
    curve.editor.click("curve-step");
    curve.settle("the mode commits", |curve| {
        curve.text().starts_with("Step\n")
    });
    assert_eq!(curve.label(), "Change Curve Interpolation");
    curve.settle("the line redraws", |curve| curve.line() != linear);
    assert_line_samples_as_the_runtime(curve);

    let stepped = curve.line();
    curve.editor.click("curve-cubic");
    curve.settle("the mode commits", |curve| {
        curve.text().starts_with("CubicSpline\n")
    });
    curve.settle("the line redraws", |curve| curve.line() != stepped);
    assert_line_samples_as_the_runtime(curve);
}
