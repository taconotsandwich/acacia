//! Embedded UI canvas lifecycle & DOM geometry extraction in the editor's
//! `Phase::EarlyUpdate` schedule, driven by `EditorSurfaces::ui_designer`.

use acacia_app::{App, FrameDemand, SortLayer, SortOrder};
use acacia_core::{AssetId, Entity, Resource, Vector2};
use acacia_ecs::{Phase, World};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_ui::managed_windows::{SHELL_WORLD_HOOKS, ShellWorldHook, WINDOW_FRONTENDS, WindowDocumentLoadError};
use acacia_editor_ui::surfaces::EditorSurfaces;
use acacia_editor_ui::ui_designer::{UIDesignerElementBox, UIDesignerLength, UIDesignerPosition};
use acacia_loader::Handle;
use acacia_node::NodeAsset;
use acacia_ui_api::UIDocumentInstanceId;
use acacia_ui_core::UINodeDocument;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_ui_mount::systems::replace_canvas_state_document;
use acacia_ui_mount::{
    CanvasScaleMode, CanvasScreenMatchMode, CascadingStyleSheets, RenderMode, UICanvas, UICanvasMount, UIDocumentStore,
};
use acacia_ui_style::Stylesheet;

use crate::designer::extract::extract_designer_elements;
use crate::designer::{DesignerElement, DesignerLength, DesignerPosition};

#[linkme::distributed_slice(SHELL_WORLD_HOOKS)]
static DESIGNER_HOOK: ShellWorldHook = ShellWorldHook { install };

#[derive(Default)]
struct UIDesignerMount {
    canvas: Option<Entity>,
    project: String,
    path: String,
    loaded: Option<(AssetId, u64)>,
    reference_resolution: [f32; 2],
    /// The sheet of each stylesheet link of the previewed document, in tree
    /// order, or `None` for one that could not be read.
    external_stylesheets: Vec<Option<Stylesheet>>,
    watched_css: Vec<String>,
    stylesheets_applied: bool,
    /// The instance the canvas mounted before it was given another document,
    /// while the canvas sync has not yet mounted that document: the
    /// stylesheets and the element snapshot wait for the instance that
    /// replaces it.
    replaced_instance: Option<UIDocumentInstanceId>,
    last_error: Option<String>,
}

impl Resource for UIDesignerMount {}

impl UIDesignerMount {
    /// Whether `state` shows the document the designer presented, rather than
    /// the one it replaced on the canvas before the canvas sync ran.
    fn shows_presented(&self, state: &acacia_ui_mount::MountedUIInstance) -> bool {
        Some(state.document_instance()) != self.replaced_instance
    }
}

pub(super) fn install(app: &mut App) {
    if app.world.get_resource::<UIDesignerMount>().is_some() {
        return;
    }
    app.add_resource(UIDesignerMount::default());
    app.add_exclusive_system(Phase::EarlyUpdate, sync_designer_canvas);
}

fn sync_designer_canvas(world: &mut World) {
    let Some(session) = world.get_resource::<SessionHandle>().map(|s| s.clone()) else {
        return;
    };
    let Some(request) = world
        .get_resource::<EditorSurfaces>()
        .map(|surfaces| surfaces.ui_designer.request.clone())
    else {
        return;
    };

    let mut mount = std::mem::take(&mut *world.resource_mut::<UIDesignerMount>());
    let mut dirty = false;

    if !request.active || request.document_path.is_empty() || request.canvas_host.is_none() {
        if let Some(canvas) = mount.canvas.take() {
            world.despawn(canvas);
            dirty = true;
        }
        mount.loaded = None;
        mount.path.clear();
        mount.external_stylesheets.clear();
        mount.watched_css.clear();
        mount.stylesheets_applied = false;
        mount.last_error = None;
        if let Some(mut surfaces) = world.get_resource_mut::<EditorSurfaces>() {
            let snap = &mut surfaces.ui_designer.snapshot;
            if snap.mounted_canvas.is_some()
                || !snap.elements.is_empty()
                || snap.mount_error.is_some()
                || !snap.document_path.is_empty()
            {
                snap.mounted_canvas = None;
                snap.document_path.clear();
                snap.revision = 0;
                snap.mount_error = None;
                snap.elements.clear();
                snap.generation += 1;
                dirty = true;
            }
        }
        *world.resource_mut::<UIDesignerMount>() = mount;
        if dirty {
            world.resource::<FrameDemand>().request_frame();
        }
        return;
    }

    let host = request.canvas_host.unwrap();
    let target = {
        let store = world.resource::<UIDocumentStore>();
        store
            .get(host)
            .and_then(|doc| doc.element_handle(world, "ui-designer-canvas"))
            .map(|element| UICanvasMount::new(host, element))
    };
    let Some(target) = target else {
        *world.resource_mut::<UIDesignerMount>() = mount;
        return;
    };

    let project = session.read().snapshot.project_path.clone();
    let previous = mount
        .loaded
        .filter(|_| mount.path == request.document_path && mount.project == project);
    let request_path = request.document_path.clone();
    let watched_css = if previous.is_some() {
        mount.watched_css.clone()
    } else {
        Vec::new()
    };
    let loaded = session
        .with_services({
            let request_path = request_path.clone();
            move |services| {
                let frontend = WINDOW_FRONTENDS
                    .first()
                    .ok_or_else(|| WindowDocumentLoadError::NoFrontend.to_string())?;
                (frontend.load_preview)(services, &request_path, previous)
                    .map(|opt| opt.map(|(asset, doc, sheets, rev)| (asset, doc, sheets, rev, Vec::new())))
                    .map_err(|error| error.to_string())
            }
        })
        .or_else(|| {
            session.with_session(move |session| {
                load_preview_from_session(session.project_path(), &request_path, &watched_css, previous)
            })
        });

    match loaded {
        Some(Ok(Some((asset, document, stylesheets, revision, css_paths)))) => {
            mount.last_error = None;
            mount.external_stylesheets = stylesheets;
            mount.watched_css = css_paths;
            mount.stylesheets_applied = false;
            let existing = mount.canvas.filter(|&canvas| world.is_alive(canvas));
            let (canvas, replaced) =
                present_preview_document(world, existing, asset, document, request.reference_resolution);
            mount.canvas = Some(canvas);
            mount.replaced_instance = replaced;
            mount.loaded = Some((asset, revision));
            mount.path = request.document_path.clone();
            mount.project = project;
            mount.reference_resolution = request.reference_resolution;
            dirty = true;
        }
        Some(Ok(None)) => {}
        Some(Err(error)) => {
            if let Some(canvas) = mount.canvas.take() {
                world.despawn(canvas);
                dirty = true;
            }
            mount.loaded = None;
            mount.path = request.document_path.clone();
            mount.project = project;
            mount.external_stylesheets.clear();
            mount.watched_css.clear();
            mount.stylesheets_applied = false;
            if mount.last_error.as_ref() != Some(&error) {
                mount.last_error = Some(error);
                dirty = true;
            }
        }
        None => {}
    }

    if let Some(canvas) = mount.canvas
        && world.is_alive(canvas)
    {
        if mount.reference_resolution != request.reference_resolution
            && let Some(mut ui_canvas) = world.get_component_mut::<UICanvas>(canvas)
        {
            ui_canvas.set_reference_resolution(Vector2::from_array(request.reference_resolution));
            mount.reference_resolution = request.reference_resolution;
            dirty = true;
        }
        if world.get_component::<UICanvasMount>(canvas).as_deref() != Some(&target) {
            acacia_ui_mount::set_canvas_mount(world, canvas, Some(target))
                .expect("ui-designer-canvas is a valid canvas mount target");
            dirty = true;
        }

        if !mount.stylesheets_applied {
            let mut store = world.resource_mut::<UIDocumentStore>();
            if let Some(state) = store.get_mut(canvas).filter(|state| mount.shows_presented(state)) {
                if !mount.external_stylesheets.is_empty() {
                    attach_external_stylesheets(state, &mount.external_stylesheets);
                    mount.stylesheets_applied = true;
                    *world.resource_mut::<UIDesignerMount>() = mount;
                    world.resource::<FrameDemand>().request_frame();
                    return;
                }
                mount.stylesheets_applied = true;
            } else {
                // The canvas was spawned or given another document this frame;
                // wait for `ui_canvas_sync_system` to mount it.
                dirty = true;
            }
        }
    }

    let extracted = mount.canvas.filter(|&c| world.is_alive(c)).and_then(|canvas| {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).filter(|state| mount.shows_presented(state))?;
        state.last_layout_size?;
        Some((
            canvas,
            extract_designer_elements(world, state)
                .iter()
                .map(element_box_from_designer)
                .collect::<Vec<_>>(),
        ))
    });

    if let Some(mut surfaces) = world.get_resource_mut::<EditorSurfaces>() {
        let snap = &mut surfaces.ui_designer.snapshot;
        let next_canvas = extracted.as_ref().map(|(c, _)| *c).or(mount.canvas);
        let next_elements = extracted.as_ref().map(|(_, els)| els.as_slice()).unwrap_or(&[]);
        let next_revision = mount.loaded.map_or(0, |(_, rev)| rev);
        let snapshot_changed = snap.mounted_canvas != next_canvas
            || snap.document_path != mount.path
            || snap.revision != next_revision
            || snap.mount_error != mount.last_error
            || snap.elements != next_elements;
        if snapshot_changed {
            snap.mounted_canvas = next_canvas;
            snap.document_path = mount.path.clone();
            snap.revision = next_revision;
            snap.mount_error = mount.last_error.clone();
            snap.elements = next_elements.to_vec();
            snap.generation += 1;
            dirty = true;
        }
    }

    if mount.canvas.is_some() && extracted.is_none() && mount.last_error.is_none() {
        dirty = true;
    }

    *world.resource_mut::<UIDesignerMount>() = mount;
    if dirty {
        world.resource::<FrameDemand>().request_frame();
    }
}

/// Show `document` on the preview canvas: `existing` when there is one, or
/// a new canvas. A canvas given another document leaves it to the canvas
/// sync, which unmounts the old one and mounts the new one afresh; a new
/// revision of the document it shows replaces that document in place, as a
/// hot reload does. Returns the canvas and, when it was given another
/// document, the instance the canvas sync unmounts.
fn present_preview_document(
    world: &mut World,
    existing: Option<Entity>,
    asset: AssetId,
    document: NodeAsset,
    reference_resolution: [f32; 2],
) -> (Entity, Option<UIDocumentInstanceId>) {
    let handle = Handle::new(asset);
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, document));
    if let Some(canvas) = existing {
        let mut component = world.get_component_mut::<UICanvas>(canvas).unwrap();
        let switched = component.document_id().id() != asset;
        component.set_document_id_handle(handle.clone());
        component.set_reference_resolution(Vector2::from_array(reference_resolution));
        let loaded_doc = handle.get().expect("the handle was loaded above");
        let replaced = world
            .resource_scope::<UIDocumentStore, _>(|world, mut store| match store.get_mut(canvas) {
                Some(state) if switched => Some(state.document_instance()),
                Some(state) => {
                    replace_canvas_state_document(world, state, &loaded_doc);
                    None
                }
                None => None,
            })
            .flatten();
        return (canvas, replaced);
    }
    let canvas = world.spawn();
    world.add_component(
        canvas,
        UICanvas::default()
            .with_document_id_handle(handle)
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
            .with_target_window(acacia_window::PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_reference_resolution(Vector2::from_array(reference_resolution))
            .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(1.0, 1.0))
            .with_depth_test(false)
            .with_face_camera(false),
    );
    (canvas, None)
}

/// Give the canvas the sheet of each of its document's stylesheet links, so
/// each cascades at its link's place.
fn attach_external_stylesheets(state: &mut acacia_ui_mount::MountedUIInstance, stylesheets: &[Option<Stylesheet>]) {
    state.pending_css_keys.clear();
    state.css_handles.clear();
    state.css_asset_orders.clear();
    state.external_stylesheets = vec![None; stylesheets.len()];
    state.stylesheet_link_slots = (0..stylesheets.len()).map(Some).collect();
    for (order, stylesheet) in stylesheets.iter().enumerate() {
        let Some(stylesheet) = stylesheet else {
            continue;
        };
        let handle = Handle::<CascadingStyleSheets>::new(AssetId::new());
        assert!(acacia_loader::engine::handle_set_loading(&handle));
        assert!(acacia_loader::engine::handle_set_loaded(
            &handle,
            acacia_ui_core::engine::cascading_style_sheets(stylesheet.clone())
        ));
        state.css_asset_orders.insert(handle.id(), order);
        state.css_handles.push(handle);
    }
}

type LoadedPreview = Option<(AssetId, NodeAsset, Vec<Option<Stylesheet>>, u64, Vec<String>)>;

fn load_preview_from_session(
    project_path: &str,
    doc_path: &str,
    watched_css: &[String],
    previous: Option<(AssetId, u64)>,
) -> Result<LoadedPreview, String> {
    let project_root = std::path::Path::new(project_path);
    let doc_file = project_root.join(doc_path);
    let markup =
        std::fs::read_to_string(&doc_file).map_err(|error| format!("cannot read UI document '{doc_path}': {error}"))?;

    let asset_id = match previous {
        Some((_, prev_revision)) if source_revision(project_root, &markup, watched_css) == prev_revision => {
            return Ok(None);
        }
        Some((asset_id, _)) => asset_id,
        None => AssetId::new(),
    };

    let document = crate::ui_document::compile(Some(&doc_file), &markup).map_err(|error| error.to_string())?;
    let (css_paths, stylesheets) = load_session_stylesheets(project_root, doc_path, &document)?;
    let revision = source_revision(project_root, &markup, &css_paths);
    Ok(Some((asset_id, document, stylesheets, revision, css_paths)))
}

fn load_session_stylesheets(
    project_root: &std::path::Path,
    doc_path: &str,
    document: &NodeAsset,
) -> Result<(Vec<String>, Vec<Option<Stylesheet>>), String> {
    let parsed = UINodeDocument::from_node_asset(document).map_err(|error| error.to_string())?;
    let mut paths = Vec::new();
    let mut stylesheets = Vec::new();
    for href in parsed.stylesheet_links() {
        let Some(rel) = resolve_stylesheet_relative_path(doc_path, href) else {
            stylesheets.push(None);
            continue;
        };
        let css_file = project_root.join(&rel);
        let css = std::fs::read_to_string(&css_file)
            .map_err(|error| format!("cannot read linked stylesheet '{rel}': {error}"))?;
        let (stylesheet, _) = acacia_ui_style::parse_stylesheet_with_diagnostics(&css);
        paths.push(rel);
        stylesheets.push(Some(stylesheet));
    }
    Ok((paths, stylesheets))
}

fn resolve_stylesheet_relative_path(document_path: &str, href: &str) -> Option<String> {
    let trimmed = href.trim();
    if trimmed.is_empty() || trimmed.contains("://") {
        return None;
    }
    let doc_norm = document_path.replace('\\', "/");
    let href_norm = trimmed.trim_start_matches('/').replace('\\', "/");
    let mut segments: Vec<&str> = Vec::new();
    if !trimmed.starts_with('/')
        && let Some((dir, _)) = doc_norm.rsplit_once('/')
    {
        segments.extend(dir.split('/').filter(|part| !part.is_empty() && *part != "."));
    }
    for part in href_norm.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            segment => segments.push(segment),
        }
    }
    (!segments.is_empty()).then(|| segments.join("/"))
}

fn source_revision(project_root: &std::path::Path, markup: &str, css_paths: &[String]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let feed = |hash: &mut u64, bytes: &[u8]| {
        for &byte in bytes {
            *hash ^= u64::from(byte);
            *hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    feed(&mut hash, markup.as_bytes());
    for rel in css_paths {
        feed(&mut hash, &[0xff]);
        feed(&mut hash, rel.as_bytes());
        feed(&mut hash, &[0]);
        if let Ok(bytes) = std::fs::read(project_root.join(rel)) {
            feed(&mut hash, &bytes);
        }
    }
    hash | 1
}

pub(super) fn element_box_from_designer(element: &DesignerElement) -> UIDesignerElementBox {
    UIDesignerElementBox {
        id: element.id.clone(),
        parent_id: element.parent_id.clone(),
        tag: element.tag.clone(),
        rect: element.rect,
        content_rect: element.content_rect,
        parent_content_rect: element.parent_content_rect,
        clip_rect: element.clip_rect,
        visible: element.visible,
        can_accept_children: element.can_accept_children,
        flex_row: element.flex_row,
        position: match element.position {
            DesignerPosition::Static => UIDesignerPosition::Static,
            DesignerPosition::Relative => UIDesignerPosition::Relative,
            DesignerPosition::Absolute => UIDesignerPosition::Absolute,
        },
        insets: element.insets.map(length_to_bridge),
        size: element.size.map(length_to_bridge),
        paint_order: element.paint_order,
        depth: element.depth,
    }
}

pub(super) fn elements_from_bridge(boxes: &[UIDesignerElementBox]) -> Vec<DesignerElement> {
    boxes
        .iter()
        .map(|entry| DesignerElement {
            id: entry.id.clone(),
            parent_id: entry.parent_id.clone(),
            tag: entry.tag.clone(),
            rect: entry.rect,
            content_rect: entry.content_rect,
            parent_content_rect: entry.parent_content_rect,
            clip_rect: entry.clip_rect,
            visible: entry.visible,
            can_accept_children: entry.can_accept_children,
            flex_row: entry.flex_row,
            position: match entry.position {
                UIDesignerPosition::Static => DesignerPosition::Static,
                UIDesignerPosition::Relative => DesignerPosition::Relative,
                UIDesignerPosition::Absolute => DesignerPosition::Absolute,
            },
            insets: entry.insets.map(length_from_bridge),
            size: entry.size.map(length_from_bridge),
            paint_order: entry.paint_order,
            depth: entry.depth,
        })
        .collect()
}

fn length_to_bridge(length: DesignerLength) -> UIDesignerLength {
    match length {
        DesignerLength::Auto => UIDesignerLength::Auto,
        DesignerLength::Px(px) => UIDesignerLength::Px(px),
        DesignerLength::Percent(pct) => UIDesignerLength::Percent(pct),
    }
}

fn length_from_bridge(length: UIDesignerLength) -> DesignerLength {
    match length {
        UIDesignerLength::Auto => DesignerLength::Auto,
        UIDesignerLength::Px(px) => DesignerLength::Px(px),
        UIDesignerLength::Percent(pct) => DesignerLength::Percent(pct),
    }
}

#[cfg(test)]
#[path = "../tests/shell/designer.rs"]
mod tests;
