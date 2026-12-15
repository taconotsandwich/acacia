//! The documents managed editor code presents, each on a canvas of its own
//! mounted where its surface sits: an editor window's in its dock panel, an
//! overlay's panel content in its panel in the viewport, and the shown
//! settings page's GUI in the Inspector's page area.

use std::collections::BTreeMap;

use acacia_app::{App, FrameDemand};
use acacia_core::{AssetId, Entity};
use acacia_ecs::{Phase, Resource, World};
use acacia_editor::panels::VIEWPORT;
use acacia_editor_host::session_thread::{
    EditorOverlayCanvases, EditorSettingsPageCanvas, EditorWindowCanvases, SessionHandle,
};
use acacia_loader::Handle;
use acacia_ui_script::UiPresentationForwarder;
use {
    acacia_ui_core::CompiledUiDocument,
    acacia_ui_mount::{
        CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UiCanvas, UiCanvasMount, UiDocumentStore, UiSelectionKey,
        systems::{notify_retired_listeners, replace_canvas_state_document},
    },
};

use crate::authoring::EditorAuthoring;

#[derive(Debug)]
pub enum WindowDocumentLoadError {
    NoFrontend,
    Load(Box<dyn std::error::Error + Send + Sync>),
}

impl WindowDocumentLoadError {
    pub fn new(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Load(Box::new(error))
    }
}

impl std::fmt::Display for WindowDocumentLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoFrontend => f.write_str("No editor window frontend is installed"),
            Self::Load(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for WindowDocumentLoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoFrontend => None,
            Self::Load(source) => Some(source.as_ref()),
        }
    }
}

pub type WindowDocumentLoad = Result<Option<(AssetId, CompiledUiDocument, u64)>, WindowDocumentLoadError>;
/// A preview document and, for each of its stylesheet links in tree order, the
/// linked sheet or `None` when it could not be read.
pub type PreviewDocumentLoad = Result<
    Option<(
        AssetId,
        CompiledUiDocument,
        Vec<Option<acacia_ui_style::Stylesheet>>,
        u64,
    )>,
    WindowDocumentLoadError,
>;

pub struct WindowFrontend {
    pub install: fn(&mut App),
    pub load:
        fn(&acacia_editor_host::editor_services::EditorServices, &str, Option<(AssetId, u64)>) -> WindowDocumentLoad,
    pub load_preview:
        fn(&acacia_editor_host::editor_services::EditorServices, &str, Option<(AssetId, u64)>) -> PreviewDocumentLoad,
}

#[linkme::distributed_slice]
pub static WINDOW_FRONTENDS: [WindowFrontend];

pub struct ShellWorldHook {
    pub install: fn(&mut App),
}

#[linkme::distributed_slice]
pub static SHELL_WORLD_HOOKS: [ShellWorldHook];

/// A surface whose managed code presents a document.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Surface {
    /// An editor window, in its dock panel.
    Window(String),
    /// An overlay's panel content, in its panel in a viewport.
    Overlay { viewport: String, id: String },
    /// One showing of the settings page Project Settings shows, in the
    /// Inspector's page area.
    SettingsPage { page: String, instance: u64 },
}

impl Surface {
    /// Where the surface's canvas mounts in the shell; `None` where the shell
    /// has no such element.
    fn target(&self, store: &UiDocumentStore) -> Option<UiCanvasMount> {
        let (collection, key, element) = match self {
            Self::Window(id) => ("dock-extensions", id.as_str(), "dock-extension"),
            Self::Overlay { viewport, id } if viewport == VIEWPORT => {
                ("viewport-overlays", id.as_str(), "viewport-overlay-content")
            }
            Self::Overlay { .. } => return None,
            Self::SettingsPage { .. } => {
                return store.iter().find_map(|(canvas, document)| {
                    Some(UiCanvasMount {
                        host: *canvas,
                        element: document.element_handle("settings-page-content")?,
                    })
                });
            }
        };
        store.iter().find_map(|(canvas, document)| {
            let view = document.element_handle(collection)?;
            let element = document.collection_item_handle(view, &UiSelectionKey::Text(key.to_owned()), element)?;
            Some(UiCanvasMount { host: *canvas, element })
        })
    }

    /// Hand the session thread the surface's canvas, or stop doing so.
    fn present(&self, world: &mut World, canvas: Option<Entity>) {
        match self {
            Self::Window(id) => {
                let canvases = world.resource_mut::<EditorWindowCanvases>();
                match canvas {
                    Some(canvas) => canvases.0.insert(id.clone(), canvas),
                    None => canvases.0.remove(id),
                };
            }
            Self::Overlay { viewport, id } => {
                let canvases = world.resource_mut::<EditorOverlayCanvases>();
                match canvas {
                    Some(canvas) => {
                        canvases
                            .0
                            .entry(viewport.clone())
                            .or_default()
                            .insert(id.clone(), canvas);
                    }
                    None => {
                        if let Some(overlays) = canvases.0.get_mut(viewport) {
                            overlays.remove(id);
                            if overlays.is_empty() {
                                canvases.0.remove(viewport);
                            }
                        }
                    }
                }
            }
            Self::SettingsPage { instance, .. } => {
                world.resource_mut::<EditorSettingsPageCanvas>().0 = canvas.map(|canvas| (*instance, canvas));
            }
        }
    }
}

struct Mount {
    canvas: Entity,
    instance: u64,
    path: String,
    project: String,
    loaded: (AssetId, u64),
}
pub(crate) trait CanvasOwner: Clone + Ord + std::fmt::Debug {
    fn present(&self, world: &mut World, canvas: Option<Entity>);
}
impl CanvasOwner for Surface {
    fn present(&self, world: &mut World, canvas: Option<Entity>) {
        Surface::present(self, world, canvas);
    }
}
impl CanvasOwner for String {
    fn present(&self, world: &mut World, canvas: Option<Entity>) {
        let canvases = &mut world.resource_mut::<EditorWindowCanvases>().0;
        if let Some(canvas) = canvas {
            canvases.insert(self.clone(), canvas);
        } else {
            canvases.remove(self);
        }
    }
}
pub(crate) struct Mounted<K = String> {
    open: BTreeMap<K, Mount>,
    errors: BTreeMap<K, String>,
}
impl<K> Default for Mounted<K> {
    fn default() -> Self {
        Self {
            open: BTreeMap::new(),
            errors: BTreeMap::new(),
        }
    }
}
#[derive(Default)]
struct Panels(Mounted<Surface>);
impl Resource for Panels {}
pub fn install(app: &mut App) {
    if app.world.get_resource::<Panels>().is_some() {
        return;
    }
    app.add_resource(Panels::default());
    app.add_resource(EditorWindowCanvases::default());
    app.add_resource(EditorOverlayCanvases::default());
    app.add_resource(EditorSettingsPageCanvas::default());
    app.add_exclusive_system(Phase::EarlyUpdate, sync);
    assert!(WINDOW_FRONTENDS.len() <= 1, "one editor frontend owns window documents");
    for frontend in WINDOW_FRONTENDS {
        (frontend.install)(app);
    }
    for hook in SHELL_WORLD_HOOKS {
        (hook.install)(app);
    }
    crate::component_guis::install(app);
}
fn sync(world: &mut World) {
    let Some(session) = world.get_resource::<SessionHandle>().map(|session| session.clone()) else {
        return;
    };
    let desired = {
        let authoring = world.resource::<EditorAuthoring>();
        let declarations = &authoring.declarations;
        let windows = declarations.windows.iter().filter_map(|window| {
            let path = window.document.clone()?;
            Some((Surface::Window(window.id.clone()), (path, window.instance)))
        });
        let overlays = declarations.overlays.iter().filter_map(|overlay| {
            let path = overlay.document.clone()?;
            let surface = Surface::Overlay {
                viewport: overlay.viewport.clone(),
                id: overlay.id.clone(),
            };
            Some((surface, (path, overlay.instance)))
        });
        let settings_page = declarations.settings_page.iter().filter_map(|page| {
            let path = page.document.clone()?;
            let surface = Surface::SettingsPage {
                page: page.path.clone(),
                instance: page.instance,
            };
            Some((surface, (path, page.instance)))
        });
        let desired: BTreeMap<_, _> = windows.chain(overlays).chain(settings_page).collect();
        desired
    };
    let mut panels = std::mem::take(&mut world.resource_mut::<Panels>().0);
    let changed = panels.sync(world, &session, desired, |store, id| id.target(store));
    world.resource_mut::<Panels>().0 = panels;
    if changed {
        world.resource::<FrameDemand>().request_frame();
    }
}
impl<K: CanvasOwner> Mounted<K> {
    /// Show what `desired` names, by id: the document's project path and
    /// which build of the editor code presents it, a new build on a new
    /// canvas. `target` finds where the shell shows an id; a canvas is made
    /// once its element exists and stays while the element comes and goes.
    /// Returns whether anything changed.
    pub(crate) fn sync(
        &mut self,
        world: &mut World,
        session: &SessionHandle,
        desired: BTreeMap<K, (String, u64)>,
        target: impl Fn(&UiDocumentStore, &K) -> Option<UiCanvasMount>,
    ) -> bool {
        let project = session.read().snapshot.project_path.clone();
        let mut changed = false;
        self.errors.retain(|id, _| desired.contains_key(id));
        self.open.retain(|id, mount| {
            if desired.get(id).is_some_and(|(_, instance)| *instance == mount.instance) && world.is_alive(mount.canvas)
            {
                return true;
            }
            withdraw_canvas(world, mount.canvas);
            id.present(world, None);
            changed = true;
            false
        });
        for (id, (path, instance)) in desired {
            let target = target(&world.resource::<UiDocumentStore>(), &id);
            if target.is_none() && !self.open.contains_key(&id) {
                continue;
            }
            let previous = self
                .open
                .get(&id)
                .filter(|mount| mount.path == path && mount.project == project)
                .map(|mount| mount.loaded);
            let request = path.clone();
            let loaded = session.with_services(move |services| {
                let frontend = WINDOW_FRONTENDS
                    .first()
                    .ok_or(WindowDocumentLoadError::NoFrontend)?;
                (frontend.load)(services, &request, previous)
            });
            match loaded {
                Some(Ok(Some((asset, document, revision)))) => {
                    self.errors.remove(&id);
                    let existing = self.open.get(&id).map(|mount| mount.canvas);
                    let canvas = present_document(world, existing, asset, document);
                    id.present(world, Some(canvas));
                    self.open.insert(
                        id.clone(),
                        Mount {
                            canvas,
                            instance,
                            path,
                            project: project.clone(),
                            loaded: (asset, revision),
                        },
                    );
                    changed = true;
                }
                Some(Err(error)) => {
                    let message = error.to_string();
                    if self.errors.get(&id) != Some(&message) {
                        tracing::error!(id = ?id, %error, "editor UI document failed to load");
                        self.errors.insert(id.clone(), message);
                    }
                }
                _ => {}
            }
            if let (Some(mount), Some(target)) = (self.open.get(&id), target)
                && world.get_component::<UiCanvasMount>(mount.canvas).as_deref() != Some(&target)
            {
                acacia_ui_mount::set_canvas_mount(world, mount.canvas, Some(target))
                    .expect("an editor UI document's element is a canvas mount");
                changed = true;
            }
        }
        changed
    }

    /// The canvases made so far, by the id each shows.
    pub(crate) fn canvases(&self) -> Vec<(K, Entity)> {
        self.open.iter().map(|(id, mount)| (id.clone(), mount.canvas)).collect()
    }
}

/// Show `document` on the canvas `id` names to the editor code: `canvas`
/// when it has one, or a new one handed to the session thread to present.
/// A canvas given another document leaves it to the canvas sync, which
/// unmounts the old one and mounts the new one afresh; a new revision of the
/// document it shows replaces that document in place, as a hot reload does.
/// The canvas is drawn where it is mounted.
fn present_document(world: &mut World, canvas: Option<Entity>, asset: AssetId, document: CompiledUiDocument) -> Entity {
    let handle = Handle::new(asset);
    assert!(handle.set_loading());
    assert!(handle.set_loaded(document));
    if let Some(canvas) = canvas {
        let component = world.get_component_mut::<UiCanvas>(canvas).unwrap();
        let revision = component.document.id() == asset;
        component.document = handle.clone();
        if revision {
            let retired = world
                .resource_mut::<UiDocumentStore>()
                .get_mut(canvas)
                .map(|state| replace_canvas_state_document(state, &handle.get().expect("the handle was loaded above")));
            if let Some(retired) = retired {
                notify_retired_listeners(world, &retired);
            }
        }
        return canvas;
    }
    let canvas = world.spawn();
    world.add_component(
        canvas,
        UiCanvas {
            document: handle,
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [1.0, 1.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            clock: None,
        },
    );
    world.resource_mut::<UiPresentationForwarder>().present(canvas);
    canvas
}

fn withdraw_canvas(world: &mut World, canvas: Entity) {
    world.resource_mut::<UiPresentationForwarder>().withdraw(canvas);
    world.despawn(canvas);
}

#[cfg(test)]
mod tests {
    //! A window's canvas given another document, and given a new revision of
    //! the one it shows, as the editor code it is presented to sees them.

    use acacia_core::{AssetId, Entity};
    use acacia_ecs::World;
    use acacia_events::EngineEventQueue;
    use acacia_ui_mount::systems::ui_canvas_sync_system;
    use acacia_ui_mount::test_support::document;
    use acacia_ui_mount::{UiDocumentStore, UiEventId, UiEventPhase};
    use acacia_ui_script::UiPresentationForwarder;

    use super::present_document;

    const PALETTE: &str = r#"<html><body><p id="palette-status">idle</p></body></html>"#;

    /// [`PALETTE`] with its status renamed: the same nodes, another id.
    const PALETTE_REVISED: &str = r#"<html><body><p id="palette-applied">idle</p></body></html>"#;

    const SWATCH: &str = r#"<html><body><p id="swatch-status">idle</p></body></html>"#;

    /// A world presenting [`PALETTE`] on a window canvas that has mounted it,
    /// with the canvas and the document's asset.
    fn palette_window() -> (World, Entity, AssetId) {
        let mut world = World::new();
        acacia_ui_mount::canvas::register_canvas_components(&mut world);
        world.insert_resource(EngineEventQueue::new());
        world.insert_resource(UiDocumentStore::new());
        world.insert_resource(UiPresentationForwarder::default());
        let palette = AssetId::new();
        let canvas = present_document(&mut world, None, palette, document(PALETTE));
        assert_eq!(sync(&mut world, canvas), [UiEventPhase::Start]);
        (world, canvas, palette)
    }

    /// Run the canvas sync in a frame of its own, and return the mount
    /// actions the forwarder hands the editor code for `canvas`, in order.
    fn sync(world: &mut World, canvas: Entity) -> Vec<UiEventPhase> {
        world.resource_mut::<EngineEventQueue>().begin_frame();
        ui_canvas_sync_system(world);
        let world = &*world;
        let forward = world
            .resources()
            .borrow_mut::<UiPresentationForwarder>()
            .expect("the forwarder is a resource")
            .forward(world);
        forward
            .map(|forward| {
                forward
                    .actions()
                    .iter()
                    .filter(|action| action.canvas == canvas && action.what().0 == UiEventId::Mount)
                    .map(|action| action.what().1)
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn a_window_given_another_document_unmounts_the_old_one_and_mounts_the_new_one() {
        let (mut world, canvas, _) = palette_window();
        let shown = present_document(&mut world, Some(canvas), AssetId::new(), document(SWATCH));
        assert_eq!(shown, canvas, "the window keeps its canvas");
        assert_eq!(
            sync(&mut world, canvas),
            [UiEventPhase::End, UiEventPhase::Start],
            "the old document unmounts before the new one mounts"
        );
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(state.element_handle("palette-status"), None);
        assert!(state.element_handle("swatch-status").is_some());
    }

    #[test]
    fn a_new_revision_of_a_windows_document_replaces_it_in_place() {
        let (mut world, canvas, palette) = palette_window();
        let instance = world
            .resource::<UiDocumentStore>()
            .get(canvas)
            .unwrap()
            .document_instance();
        present_document(&mut world, Some(canvas), palette, document(PALETTE_REVISED));
        assert_eq!(sync(&mut world, canvas), [], "a revision does not remount");
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(state.document_instance(), instance);
        assert_eq!(state.element_handle("palette-status"), None);
        assert!(state.element_handle("palette-applied").is_some());
    }
}
