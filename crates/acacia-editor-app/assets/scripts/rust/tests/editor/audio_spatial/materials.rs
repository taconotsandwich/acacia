//! The surface material document's panel in the running editor: its values
//! through the file and back, the node that takes it, and the references no
//! asset answers.

use crate::audio_documents::{AUDIO_WINDOW, Documents, MATERIAL_PATH};

use super::*;

const AUTHORED: &str = "type = \"acacia.audio.audiosurfacematerial\"\nname = \"brick\"\nabsorption = [0.1, 0.2, 0.3]\n";
const BRICK: &str = "project://assets/audio/brick.acaciadata";
const GONE: &str = "project://assets/audio/gone.acaciadata";

const SURFACE: &str = "AudioSurface";
const SURFACE_FIELD: &str = "Material";
const ROOM: &str = "AudioRoom";
const ROOM_FIELD: &str = "WallMaterial";

const TITLE: &str = "audio-doc-title";
const STATUS: &str = "audio-doc-status";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const SAVE: &str = "audio-doc-save";
const RELOAD: &str = "audio-doc-reload";
const UNDO: &str = "audio-doc-undo";
const REDO: &str = "audio-doc-redo";
const NEXT_PANEL: &str = "audio-doc-next-panel";
const SPATIAL_WINDOW: &str = "acacia-audio.spatial";
const NEW_NAME: &str = "spatial-new-name";
const NEW_MATERIAL: &str = "spatial-new-material";
const HUB_STATUS: &str = "spatial-status";
const NAME: &str = "material-name";
const OCCLUSION: &str = "material-occlusion";
const OBSTRUCTION: &str = "material-obstruction";
const ABSORPTION_LOW: &str = "material-absorption-low";
const ABSORPTION_MID: &str = "material-absorption-mid";
const ASSIGN: &str = "material-assign";
const CHECK: &str = "material-check";
const MISSING: &str = "material-missing";

/// A world of a surface, a room, a node with neither, and a surface naming a
/// material no asset is.
fn world(session: &mut EditorSession) {
    session.set_component_manifest(audio_manifest());
    assert!(session.new_world(None).is_success());
    place(session, "wall", SURFACE, [0.0; 3], &[]);
    place(session, "hall", ROOM, [0.0; 3], &[]);
    place(
        session,
        "broken",
        SURFACE,
        [0.0; 3],
        &[(SURFACE_FIELD, GONE)],
    );
    assert!(session.clear_selection().is_success());
    let (created, _) = session.create_node_with_preset("bare", &[], NodeDimension::D3);
    assert!(created.is_success(), "{created:?}");
}

struct Panel {
    editor: Documents,
}

impl Panel {
    /// The package's window on the material document.
    fn open() -> Self {
        let mut panel = Self {
            editor: Documents::package_window(AUDIO_WINDOW, world),
        };
        let opened = panel
            .editor
            .thread
            .handle()
            .with_services(|services| {
                let asset = services
                    .session()
                    .borrow()
                    .snapshot()
                    .assets
                    .iter()
                    .find(|asset| asset.path == MATERIAL_PATH)
                    .cloned()
                    .ok_or_else(|| format!("no asset at {MATERIAL_PATH}"))?;
                services.open_asset_in_extension_window(&asset)
            })
            .unwrap();
        assert_eq!(opened, Ok(true));
        run_until_idle(&mut panel.editor.app);
        panel.show_material();
        panel.settle_shown(NAME, "brick");
        panel
    }

    /// Bring the material panel up: a document opens on its source.
    fn show_material(&mut self) {
        self.editor.settle("a document panel shows", |editor| {
            !editor.shown(TITLE).is_empty()
        });
        if !self.editor.shown(TITLE).ends_with(" - Material") {
            self.click(NEXT_PANEL);
        }
        self.editor.settle("the material panel shows", |editor| {
            editor.shown(TITLE).ends_with(" - Material")
        });
    }

    fn stop(self) {
        self.editor.stop();
    }

    /// The window's canvas that shows `id`, once one does.
    fn canvas(&mut self, id: &str) -> acacia_core::Entity {
        let of = |editor: &Documents| {
            let store = editor.app.world.resource::<UiDocumentStore>();
            let canvas = store
                .iter()
                .find(|(_, document)| document.element_handle(id).is_some())
                .map(|(canvas, _)| *canvas);
            canvas
        };
        let what = format!("{id} is shown");
        self.editor.settle(&what, |editor| of(editor).is_some());
        of(&self.editor).unwrap()
    }

    fn type_into(&mut self, id: &str, value: &str) {
        let canvas = self.canvas(id);
        let source = {
            let store = self.editor.app.world.resource::<UiDocumentStore>();
            let document = store.get(canvas).unwrap();
            let element = document.element_handle(id).unwrap();
            acacia_ui::UiActionSource::new(document, document.resolve(element).unwrap())
        };
        type_field(&mut self.editor.app, canvas, &source, value);
    }

    fn click(&mut self, id: &str) {
        let canvas = self.canvas(id);
        let center = {
            let store = self.editor.app.world.resource::<UiDocumentStore>();
            let document = store.get(canvas).unwrap();
            let element = document.element_handle(id).unwrap();
            let rect =
                acacia_ui::presentation_element_rect(&self.editor.app.world, document, element)
                    .unwrap();
            [
                rect.x + rect.width.get() / 2.0,
                rect.y + rect.height.get() / 2.0,
            ]
        };
        pointer_frame(&mut self.editor.app, center, true);
        pointer_frame(&mut self.editor.app, center, false);
        run_until_idle(&mut self.editor.app);
    }

    fn settle_shown(&mut self, id: &str, text: &str) {
        let what = format!("{id} shows {text}");
        self.editor.settle(&what, |editor| editor.shown(id) == text);
    }

    fn settle_diagnostic(&mut self, part: &str) {
        let what = format!("a diagnostic names {part}");
        self.editor
            .settle(&what, |editor| editor.shown(DIAGNOSTICS).contains(part));
    }

    fn settle_disk(&mut self, text: &str) {
        let file = self.editor.project.path().join(MATERIAL_PATH);
        self.editor.settle("the file holds the document", |_| {
            std::fs::read_to_string(&file).unwrap() == text
        });
    }

    fn disk(&self) -> String {
        std::fs::read_to_string(self.editor.project.path().join(MATERIAL_PATH)).unwrap()
    }

    fn session<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut EditorSession) -> T + Send + 'static,
    ) -> T {
        self.editor
            .thread
            .handle()
            .with_services(move |services| job(&mut services.session().borrow_mut()))
            .unwrap()
    }

    fn select(&self, name: &str) {
        let node = node_named(&self.editor, name);
        self.session(move |session| {
            session.select_node(&node);
        });
    }

    /// Write `value` to a node's field, the way the Inspector's row does.
    fn set(&self, name: &str, component: &'static str, field: &'static str, value: &'static str) {
        let node = node_named(&self.editor, name);
        let set = self.session(move |session| {
            session.set_node_component_field(&node, component, field, value)
        });
        assert!(set.is_success(), "{set:?}");
    }

    fn settle_names(&mut self, name: &str, component: &str, field: &str, reference: &str) {
        let what = format!("{name} names {reference:?}");
        self.editor.settle(&what, |editor| {
            names(editor, name, component, field) == reference
        });
    }
}

fn node_named(editor: &Documents, name: &str) -> String {
    let wanted = name.to_owned();
    editor
        .thread
        .handle()
        .with_services(move |services| {
            let snapshot = services.session().borrow().snapshot();
            let node = snapshot.nodes.iter().find(|node| node.name == wanted);
            node.map(|node| node.id.clone())
        })
        .unwrap()
        .unwrap_or_else(|| panic!("no node named {name}"))
}

/// The text a node's component stores in `field`.
fn names(editor: &Documents, name: &str, component: &str, field: &str) -> String {
    let [wanted, component, field] = [name, component, field].map(str::to_owned);
    editor
        .thread
        .handle()
        .with_services(move |services| {
            let snapshot = services.session().borrow().snapshot();
            let node = snapshot.nodes.iter().find(|node| node.name == wanted);
            node.and_then(|node| {
                node.components
                    .get(&component)?
                    .as_table()?
                    .get(&field)?
                    .as_str()
            })
            .unwrap_or_default()
            .to_owned()
        })
        .unwrap()
}

#[test]
fn a_material_round_trips_through_its_panel() {
    let _turn = managed_session_turn();
    let mut panel = Panel::open();
    panel.settle_shown(ABSORPTION_MID, "0.2");
    panel.settle_shown(OCCLUSION, "0");
    assert_eq!(panel.disk(), AUTHORED);

    panel.type_into(ABSORPTION_LOW, "loud");
    panel.settle_diagnostic("'loud' is not a number");
    panel.type_into(ABSORPTION_LOW, "2");
    panel.settle_shown(STATUS, "Unsaved changes");
    panel.click(SAVE);
    panel.settle_diagnostic("absorption[0]");
    assert_eq!(panel.disk(), AUTHORED, "a refused save leaves the file");

    panel.type_into(NAME, "wet brick");
    panel.type_into(OCCLUSION, "0.25");
    panel.type_into(OBSTRUCTION, "0.75");
    panel.type_into(ABSORPTION_LOW, "0.5");
    panel.click(SAVE);
    panel.settle_shown(STATUS, "Saved");
    let saved = panel.disk();
    let document: toml_edit::DocumentMut = saved.parse().unwrap();
    assert_eq!(
        document["type"].as_str(),
        Some("acacia.audio.audiosurfacematerial")
    );
    assert_eq!(document["name"].as_str(), Some("wet brick"));
    assert_eq!(document["transmission"]["occlusion"].as_float(), Some(0.25));
    assert_eq!(
        document["transmission"]["obstruction"].as_float(),
        Some(0.75)
    );
    let absorption: Vec<_> = document["absorption"]
        .as_array()
        .unwrap()
        .iter()
        .map(|band| band.as_float().unwrap())
        .collect();
    assert_eq!(absorption, [0.5, 0.2, 0.3], "typed decimals stay decimal");

    panel.click(RELOAD);
    panel.settle_shown(NAME, "wet brick");
    panel.settle_shown(OBSTRUCTION, "0.75");
    panel.settle_shown(ABSORPTION_LOW, "0.5");

    panel.click(UNDO);
    panel.settle_disk(AUTHORED);
    panel.settle_shown(NAME, "brick");
    panel.click(REDO);
    panel.settle_disk(&saved);
    panel.settle_shown(OCCLUSION, "0.25");
    panel.stop();
}

#[test]
fn a_material_goes_on_the_selected_surface_or_rooms_walls() {
    let _turn = managed_session_turn();
    let mut panel = Panel::open();
    panel.select("wall");
    panel.click(ASSIGN);
    panel.settle_names("wall", SURFACE, SURFACE_FIELD, BRICK);

    panel.select("hall");
    panel.click(ASSIGN);
    panel.settle_names("hall", ROOM, ROOM_FIELD, BRICK);

    panel.click(UNDO);
    panel.settle_names("hall", ROOM, ROOM_FIELD, "");
    assert_eq!(names(&panel.editor, "wall", SURFACE, SURFACE_FIELD), BRICK);
    panel.click(REDO);
    panel.settle_names("hall", ROOM, ROOM_FIELD, BRICK);

    panel.select("bare");
    panel.click(ASSIGN);
    panel.settle_diagnostic("AudioSurface");
    panel.stop();
}

#[test]
fn the_panel_names_the_nodes_whose_material_no_asset_answers() {
    let _turn = managed_session_turn();
    let mut panel = Panel::open();
    let broken = format!("broken: Reference '{GONE}' names no asset in this project.");
    panel.settle_shown(MISSING, &broken);

    panel.select("wall");
    panel.click(ASSIGN);
    panel.settle_names("wall", SURFACE, SURFACE_FIELD, BRICK);
    panel.settle_shown(MISSING, &broken);

    panel.set("broken", SURFACE, SURFACE_FIELD, BRICK);
    panel.click(CHECK);
    panel.settle_shown(MISSING, "");

    panel.set("hall", ROOM, ROOM_FIELD, GONE);
    panel.click(CHECK);
    let hall = format!("hall: Reference '{GONE}' names no asset in this project.");
    panel.settle_shown(MISSING, &hall);
    panel.stop();
}

#[test]
fn the_spatial_window_starts_a_new_material() {
    let _turn = managed_session_turn();
    let mut panel = Panel {
        editor: Documents::package_window(SPATIAL_WINDOW, world),
    };
    panel.type_into(NEW_NAME, "brick");
    panel.click(NEW_MATERIAL);
    panel.editor.settle("the hub says why not", |editor| {
        editor.shown(HUB_STATUS).contains("already exists")
    });

    panel.type_into(NEW_NAME, "tile");
    panel.click(NEW_MATERIAL);
    panel.show_material();
    panel.settle_shown(NAME, "tile");
    let file = panel
        .editor
        .project
        .path()
        .join("assets/audio/tile.acaciadata");
    let text = std::fs::read_to_string(file).unwrap();
    assert!(text.starts_with("type = \"acacia.audio.audiosurfacematerial\""));
    panel.stop();
}
