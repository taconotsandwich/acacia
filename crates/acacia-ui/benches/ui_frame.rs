//! Instruction counts for the UI frame of a mounted screen.
//!
//! The app runs `InputPlugin` and `UIPlugin` with no device, so a frame is
//! every pass from input routing to the painted draw list and stops before the
//! upload. The screen is an inventory: a header, a search field and a grid of
//! cards of ten elements each, of which the window shows the first rows. The
//! list is a virtual collection in a panel of its own.
//!
//! `ui.frame`, `ui.list` and `ui.field` count a whole frame. `ui.style`,
//! `ui.paint` and `ui.input` count one system of it, with the rest of the
//! frame run before or after the count.
//!
//! Where the heap puts a frame's buffers moves a small count by up to 2%, so
//! the small screens and the change of one class are counted eight times over:
//! on eight screens, and on eight cards of one screen, each resolved by
//! itself.

use acacia_ui_mount::engine::UICanvasDocumentHandle;
use std::hint::black_box;
use std::time::Duration;

use acacia_app::{App, FrameExecution};
use acacia_benchmark_support::{Instructions, criterion_parameterized_cases};
use acacia_core::{AssetId, Entity, Vector2};
use acacia_ecs::World;
use acacia_input_core::PointerId;
use acacia_loader::Handle;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_node::{NodeAsset, NodeAssetLoader};
use acacia_ui::UIPlugin;
use acacia_ui_api::{UICollectionChange, UICollectionField, UICollectionId, UICollectionKey, UICollectionRecord};
use acacia_ui_mount::engine::document_from_world;
use acacia_ui_mount::{CanvasScaleMode, RenderMode, UICanvas};
use acacia_ui_paint::UIDrawList;
use acacia_window::{
    PRIMARY_WINDOW_ID, PointerKind, WindowCommands, WindowEvent, WindowEventKind, WindowInputFrames, WindowState,
    WindowTextEvent, Windows,
};
use criterion::measurement::Measurement;
use criterion::{Criterion, criterion_main};

const STYLE: &str = "
:root { --panel: #20242c; --ink: #e8e6e3; --accent: #d9a441; }
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#screen { display: flex; flex-direction: column; width: 100%; height: 100%;
  background-color: #14171c; color: var(--ink); font-size: 14px; }
#header { display: flex; flex-direction: row; align-items: center; height: 48px; padding: 0 16px; }
#title { font-size: 20px; font-weight: 700; margin-right: 24px; }
#search { width: 200px; height: 28px; }
#grid { display: flex; flex-direction: row; flex-wrap: wrap; flex-grow: 1; min-height: 0;
  padding: 8px; overflow-y: scroll; }
.card { display: flex; flex-direction: column; box-sizing: border-box; width: 184px; height: 128px;
  margin: 4px; padding: 8px; border: 1px solid #333a45; border-radius: 6px; background-color: var(--panel); }
.card:hover { border-color: var(--accent); }
.card.owned { background-color: #2b3a2e; }
.card.owned .value { color: #8fd694; }
.icon { width: 24px; height: 24px; border-radius: 12px; background-color: #48505e; }
.text { display: flex; flex-direction: column; }
.name { font-weight: 700; }
.meta { font-size: 12px; color: #9aa3af; }
.price { display: flex; flex-direction: row; justify-content: space-between; }
.buy { height: 20px; font-size: 12px; background-color: var(--accent); color: #14171c; }
.buy:hover { background-color: #f0be60; }
.light .card { background-color: #f4f1ea; }
.light .name, .light .value { color: #14171c; }
acacia-list-view { width: 480px; height: 400px; }
.row { display: flex; flex-direction: row; justify-content: space-between; height: 24px; }
";

/// The elements of a screen that are not in a card.
const CHROME: usize = 5;
const CARD: usize = 10;
/// How often a cheap case is counted; see the module documentation.
const REPEATS: usize = 8;
const WINDOW: [u32; 2] = [1280, 720];

fn screen(elements: usize) -> String {
    let cards = (elements - CHROME) / CARD;
    let mut body = String::from(
        "<div id=\"screen\"><div id=\"header\"><span id=\"title\">Inventory</span>\
         <input id=\"search\" type=\"text\" aria-label=\"Search\"></div><div id=\"grid\">",
    );
    for card in 0..cards {
        body.push_str(&format!(
            "<div id=\"card-{card}\" class=\"card\"><div class=\"icon\"></div>\
             <div class=\"text\"><span class=\"name\">Iron lantern {card}</span>\
             <span class=\"meta\">Common, {}.{} kg</span></div>\
             <div class=\"price\"><span class=\"label\">Price</span>\
             <span id=\"value-{card}\" class=\"value\">{}</span></div>\
             <button id=\"buy-{card}\" class=\"buy\"><span>Buy</span></button></div>",
            card % 7,
            card % 10,
            100 + card * 37 % 900,
        ));
    }
    body.push_str("</div></div>");
    body
}

const LIST: &str =
    "<acacia-list-view id=\"list\" acacia-items=\"rows\" acacia-item-template=\"row\"></acacia-list-view>";
const ROW: &str = "<template name=\"row\"><div id=\"row\" class=\"row\" acacia-item-key=\"$key\">\
    <span id=\"name\" acacia-bind-text=\"$item.name\"></span>\
    <span id=\"count\" acacia-bind-text=\"$item.count\"></span></div></template>";

fn compiled(template: &str, body: &str) -> Handle<NodeAsset> {
    let html = format!("<!DOCTYPE html><html><head><style>{STYLE}</style>{template}</head><body>{body}</body></html>");
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).expect("the engine manifest assembles");
    let compiled = acacia_ui_compiler::compile_ui_document("bench/screen.html", &html, &manifest).expect("compiles");
    let bytes =
        acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&compiled)).expect("encodes");
    let id = AssetId::from_uuid(uuid::Uuid::from_u128(0x5c4ee7));
    let loaded = NodeAssetLoader.load(&bytes, &mut LoadContext::new(id)).expect("loads");
    let handle = Handle::new(id);
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, loaded));
    handle
}

struct Mounted {
    app: App,
    canvas: Entity,
}

impl Mounted {
    /// The document mounted and settled: its glyphs are in the atlas, nothing
    /// is dirty and the last paint is kept.
    fn new(document: Handle<NodeAsset>) -> Self {
        let mut app = App::new();
        let window = WindowState {
            width: WINDOW[0],
            height: WINDOW[1],
            ..WindowState::default()
        };
        app.add_resource(Windows::from_primary(window.clone()));
        app.add_resource(window);
        app.add_resource(WindowCommands::default());
        app.add_plugin(acacia_input::InputPlugin);
        app.add_plugin(UIPlugin);
        let canvas = app.world.spawn();
        app.world.add_component(
            canvas,
            UICanvas::default()
                .with_document_id_handle(document)
                .with_target_window(PRIMARY_WINDOW_ID)
                .with_mode(RenderMode::ScreenSpaceOverlay)
                .with_scale_mode(CanvasScaleMode::ConstantPixelSize),
        );
        let mut mounted = Self { app, canvas };
        mounted.input([WindowEventKind::Focused(true)]);
        mounted.settle();
        mounted
    }

    fn screen(elements: usize) -> Self {
        let mut mounted = Self::new(compiled("", &screen(elements)));
        let mounted_elements = document_from_world(&mut mounted.app.world, mounted.canvas)
            .query_selector_all("#screen, #screen *")
            .len();
        assert_eq!(mounted_elements, elements);
        let center = mounted.center("card-1");
        mounted.input([pointer(center)]);
        mounted.settle();
        assert!(mounted.has("#card-1:hover"));
        mounted
    }

    fn list(rows: i64) -> Self {
        let mut mounted = Self::new(compiled(ROW, LIST));
        let records: Vec<_> = (0..rows).map(|key| record(key, "Iron lantern")).collect();
        document_from_world(&mut mounted.app.world, mounted.canvas)
            .replace_collection(rows_collection(), &records)
            .expect("the list takes its rows");
        mounted.settle();
        assert!(mounted.row(0).is_some());
        assert!(mounted.row(rows - 1).is_none(), "only the rows in view are mounted");
        mounted
    }

    fn frame(&mut self) {
        self.app.run_frame(FrameExecution::UpdateAndRender);
    }

    /// Starts the window's next input frame with `events` in it.
    fn input(&mut self, events: impl IntoIterator<Item = WindowEventKind>) {
        let mut frames = self.app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        for kind in events {
            frames.ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind,
            });
        }
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            self.frame();
            self.input([]);
        }
    }

    fn center(&mut self, id: &str) -> [f32; 2] {
        let document = document_from_world(&mut self.app.world, self.canvas);
        let element = document.get_element_by_id(id).expect("the screen has the element");
        let rect = element.get_bounding_client_rect();
        assert!(rect.width > 0.0 && rect.y + rect.height < WINDOW[1] as f32);
        [rect.x + rect.width * 0.5, rect.y + rect.height * 0.5]
    }

    fn has(&mut self, selector: &str) -> bool {
        !document_from_world(&mut self.app.world, self.canvas)
            .query_selector_all(selector)
            .is_empty()
    }

    fn set_text(&mut self, id: &str, text: &str) {
        let document = document_from_world(&mut self.app.world, self.canvas);
        let element = document.get_element_by_id(id).expect("the screen has the element");
        assert_eq!(element.set_text_content(text), Ok(()));
    }

    fn width(&mut self, id: &str) -> f32 {
        let document = document_from_world(&mut self.app.world, self.canvas);
        let element = document.get_element_by_id(id).expect("the screen has the element");
        element.get_bounding_client_rect().width
    }

    fn add_class(&mut self, id: &str, class: &str) {
        let document = document_from_world(&mut self.app.world, self.canvas);
        let element = document.get_element_by_id(id).expect("the screen has the element");
        assert_eq!(element.class_list().add(class), Ok(()));
    }

    fn row(&mut self, key: i64) -> Option<f32> {
        let document = document_from_world(&mut self.app.world, self.canvas);
        let list = document.get_element_by_id("list").expect("the list is mounted");
        let row = document.find_collection_item(&list, &UICollectionKey::Integer(key), "row")?;
        Some(row.get_bounding_client_rect().y)
    }

    /// How many painted rectangles are filled with `rgb`.
    fn filled(&self, rgb: [u8; 3]) -> usize {
        let list = self.app.world.resource::<UIDrawList>();
        let near = |have: f32, want: u8| (have - f32::from(want) / 255.0).abs() < 0.002;
        list.rect_instances
            .iter()
            .filter(|rect| rect.color.iter().zip(rgb).all(|(have, want)| near(*have, want)))
            .count()
    }

    fn painted(&self) -> usize {
        self.app.world.resource::<UIDrawList>().rect_instances.len()
    }
}

fn pointer([x, y]: [f32; 2]) -> WindowEventKind {
    WindowEventKind::PointerMoved {
        pointer: PointerId::MOUSE,
        kind: PointerKind::Mouse,
        x,
        y,
        pressure: None,
    }
}

fn rows_collection() -> UICollectionId {
    UICollectionId::from_name("rows")
}

fn record(key: i64, name: &str) -> UICollectionRecord {
    UICollectionRecord::new(
        key,
        vec![
            UICollectionField::new("name", format!("{name} {key}")),
            UICollectionField::new("count", (key % 40).to_string()),
        ],
    )
}

fn counted(world: &mut World, system: fn(&mut World)) {
    Instructions.start();
    system(black_box(world));
    Instructions.end(());
}

fn counted_frame(mounted: &mut Mounted) {
    Instructions.start();
    black_box(&mut *mounted).frame();
    Instructions.end(());
}

/// One change to a settled screen, and what is counted after it.
#[derive(Clone, Copy)]
enum Step {
    /// Nothing, with the pointer resting on a card.
    Idle,
    /// Nothing, after the pointer left the window.
    IdleNoPointer,
    Label,
    TypeInField,
    StyleOne,
    StyleTree,
    Paint,
    RoutePointer,
    FocusNext,
}

fn screen_step(mounted: &mut Mounted, step: Step) {
    match step {
        Step::Idle | Step::IdleNoPointer => {
            if matches!(step, Step::IdleNoPointer) {
                mounted.input([WindowEventKind::PointerLeft {
                    pointer: PointerId::MOUSE,
                    ends_press: false,
                }]);
                mounted.settle();
                assert!(!mounted.has("#card-1:hover"));
            }
            let painted = mounted.painted();
            counted_frame(mounted);
            assert!(painted > 0);
            assert_eq!(mounted.painted(), painted);
        }
        Step::Label => {
            let width = mounted.width("value-2");
            mounted.set_text("value-2", "12850");
            counted_frame(mounted);
            assert!(mounted.width("value-2") > width);
        }
        Step::TypeInField => {
            focus(mounted, "search");
            mounted.settle();
            mounted.input([
                WindowEventKind::KeyboardInput {
                    control_path: "Keyboard/KeyA".into(),
                    pressed: true,
                },
                WindowEventKind::Text(WindowTextEvent::Committed("a".into())),
            ]);
            counted_frame(mounted);
            let document = document_from_world(&mut mounted.app.world, mounted.canvas);
            let field = document.get_element_by_id("search").expect("the screen has a field");
            assert_eq!(field.value(), "a");
        }
        Step::StyleOne => {
            for card in 0..REPEATS {
                mounted.add_class(&format!("card-{card}"), "owned");
                counted(
                    &mut mounted.app.world,
                    acacia_ui_mount::systems::style::ui_style_resolution_system,
                );
                assert_eq!(mounted.filled([0x2b, 0x3a, 0x2e]), card);
                mounted.frame();
                assert_eq!(mounted.filled([0x2b, 0x3a, 0x2e]), card + 1);
            }
        }
        Step::StyleTree => {
            mounted.add_class("screen", "light");
            counted(
                &mut mounted.app.world,
                acacia_ui_mount::systems::style::ui_style_resolution_system,
            );
            mounted.frame();
            assert!(mounted.filled([0xf4, 0xf1, 0xea]) > 20);
        }
        Step::Paint => {
            mounted.add_class("card-2", "owned");
            mounted.app.run_frame(FrameExecution::UpdateOnly);
            assert_eq!(mounted.filled([0x2b, 0x3a, 0x2e]), 0);
            counted(&mut mounted.app.world, acacia_ui_draw::ui_paint_system);
            assert_eq!(mounted.filled([0x2b, 0x3a, 0x2e]), 1);
        }
        Step::RoutePointer => {
            let center = mounted.center("card-3");
            mounted.input([pointer(center)]);
            acacia_window::sync_window_input_feed(&mut mounted.app.world);
            counted(&mut mounted.app.world, acacia_ui_input::ui_input_system);
            assert!(mounted.has("#card-3:hover"));
        }
        Step::FocusNext => {
            focus(mounted, "buy-2");
            mounted.settle();
            mounted.input([WindowEventKind::KeyboardInput {
                control_path: "Keyboard/Tab".into(),
                pressed: true,
            }]);
            acacia_window::sync_window_input_feed(&mut mounted.app.world);
            counted(&mut mounted.app.world, acacia_ui_input::ui_input_system);
            assert!(mounted.has("#buy-3:focus"));
        }
    }
}

fn focus(mounted: &mut Mounted, id: &str) {
    let document = document_from_world(&mut mounted.app.world, mounted.canvas);
    let element = document.get_element_by_id(id).expect("the screen has the element");
    assert_eq!(element.focus(), Ok(()));
}

fn screen_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("ui/screen");
    criterion_parameterized_cases!(
        group,
        [
            ("ui.frame.idle.elements-505.screens-8", (505, REPEATS, Step::Idle)),
            ("ui.frame.idle.elements-5005", (5005, 1, Step::Idle)),
            ("ui.frame.idle-no-pointer.elements-5005", (5005, 1, Step::IdleNoPointer)),
            ("ui.frame.label.elements-505.screens-8", (505, REPEATS, Step::Label)),
            ("ui.frame.label.elements-5005", (5005, 1, Step::Label)),
            (
                "ui.field.type.elements-505.screens-8",
                (505, REPEATS, Step::TypeInField)
            ),
            ("ui.style.class-one.elements-5005.changes-8", (5005, 1, Step::StyleOne)),
            ("ui.style.class-tree.elements-5005", (5005, 1, Step::StyleTree)),
            ("ui.paint.elements-5005", (5005, 1, Step::Paint)),
            ("ui.input.pointer-move.elements-5005", (5005, 1, Step::RoutePointer)),
            ("ui.input.focus-next.elements-5005", (5005, 1, Step::FocusNext)),
        ],
        |b, &(elements, screens, step): &(usize, usize, Step)| {
            b.iter_custom(|iterations| {
                for _ in 0..iterations * screens as u64 {
                    screen_step(&mut Mounted::screen(elements), step);
                }
                Duration::ZERO
            });
        },
    );
    group.finish();
}

fn list_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("ui/list");
    criterion_parameterized_cases!(
        group,
        [
            ("ui.list.insert.rows-1000", (1000, true)),
            ("ui.list.scroll.rows-1000", (1000, false)),
        ],
        |b, &(rows, insert): &(i64, bool)| {
            b.iter_custom(|iterations| {
                for _ in 0..iterations {
                    let mut mounted = Mounted::list(rows);
                    let document = document_from_world(&mut mounted.app.world, mounted.canvas);
                    if insert {
                        let first = UICollectionChange::Insert {
                            record: record(rows, "New lantern"),
                            after: None,
                        };
                        assert_eq!(document.apply_collection_diff(rows_collection(), &[first]), Ok(()));
                        counted_frame(&mut mounted);
                        assert_eq!(mounted.row(rows), Some(0.0));
                    } else {
                        let list = document.get_element_by_id("list").expect("the list is mounted");
                        assert_eq!(list.set_scroll_offset(Vector2::new(0.0, 12_000.0)), Ok(()));
                        counted_frame(&mut mounted);
                        assert_eq!(mounted.row(500), Some(0.0));
                    }
                }
                Duration::ZERO
            });
        },
    );
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, screen_cases, list_cases);
criterion_main!(benches);
