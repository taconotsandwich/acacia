//! Embedded UI canvas lifecycle & DOM geometry extraction in the editor's
//! `Phase::EarlyUpdate` schedule, driven by `EditorSurfaces::ui_designer`.

use acacia_app::{App, FrameDemand};
use acacia_core::{AssetId, Entity, Resource};
use acacia_ecs::{Phase, World};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_ui::managed_windows::{SHELL_WORLD_HOOKS, ShellWorldHook, WINDOW_FRONTENDS};
use acacia_editor_ui::surfaces::EditorSurfaces;
use acacia_editor_ui::ui_designer::{UiDesignerElementBox, UiDesignerLength, UiDesignerPosition};
use acacia_loader::Handle;
use acacia_ui_core::CompiledUiDocument;
use acacia_ui_mount::{
    CanvasScaleMode, CanvasScreenMatchMode, CascadingStyleSheets, RenderMode, UICanvas, UICanvasMount, UiDocumentStore,
};
use acacia_ui_style::Stylesheet;

use crate::designer::extract::extract_designer_elements;
use crate::designer::{DesignerElement, DesignerLength, DesignerPosition};

#[linkme::distributed_slice(SHELL_WORLD_HOOKS)]
static DESIGNER_HOOK: ShellWorldHook = ShellWorldHook { install };

#[derive(Default)]
struct UiDesignerMount {
    canvas: Option<Entity>,
    project: String,
    path: String,
    loaded: Option<(AssetId, u64)>,
    reference_resolution: [f32; 2],
    external_stylesheets: Vec<Stylesheet>,
    watched_css: Vec<String>,
    stylesheets_applied: bool,
    last_error: Option<String>,
}

impl Resource for UiDesignerMount {}

pub(super) fn install(app: &mut App) {
    if app.world.get_resource::<UiDesignerMount>().is_some() {
        return;
    }
    app.add_resource(UiDesignerMount::default());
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

    let mut mount = std::mem::take(world.resource_mut::<UiDesignerMount>());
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
        if let Some(surfaces) = world.get_resource_mut::<EditorSurfaces>() {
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
        *world.resource_mut::<UiDesignerMount>() = mount;
        if dirty {
            world.resource::<FrameDemand>().request_frame();
        }
        return;
    }

    let host = request.canvas_host.unwrap();
    let target = {
        let store = world.resource::<UiDocumentStore>();
        store
            .get(host)
            .and_then(|doc| doc.element_handle("ui-designer-canvas"))
            .map(|element| UICanvasMount { host, element })
    };
    let Some(target) = target else {
        *world.resource_mut::<UiDesignerMount>() = mount;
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
                    .ok_or("No editor window frontend is installed")?;
                (frontend.load_preview)(services, &request_path, previous)
                    .map(|opt| opt.map(|(asset, doc, sheets, rev)| (asset, doc, sheets, rev, Vec::new())))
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
            let canvas = present_preview_document(world, existing, asset, document, request.reference_resolution);
            mount.canvas = Some(canvas);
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
            && let Some(ui_canvas) = world.get_component_mut::<UICanvas>(canvas)
        {
            ui_canvas.reference_resolution = request.reference_resolution;
            mount.reference_resolution = request.reference_resolution;
            dirty = true;
        }
        if world.get_component::<UICanvasMount>(canvas).as_deref() != Some(&target) {
            acacia_ui_mount::set_canvas_mount(world, canvas, Some(target))
                .expect("ui-designer-canvas is a valid canvas mount target");
            dirty = true;
        }

        if !mount.stylesheets_applied {
            let store = world.resource_mut::<UiDocumentStore>();
            if let Some(state) = store.get_mut(canvas) {
                if !mount.external_stylesheets.is_empty() {
                    attach_external_stylesheets(state, &mount.external_stylesheets);
                    mount.stylesheets_applied = true;
                    *world.resource_mut::<UiDesignerMount>() = mount;
                    world.resource::<FrameDemand>().request_frame();
                    return;
                }
                mount.stylesheets_applied = true;
            } else {
                // Canvas was spawned/replaced this frame; wait for `ui_canvas_sync_system` + layout.
                dirty = true;
            }
        }
    }

    let extracted = mount.canvas.filter(|&c| world.is_alive(c)).and_then(|canvas| {
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(canvas)?;
        state.last_layout_size?;
        Some((
            canvas,
            extract_designer_elements(state)
                .iter()
                .map(element_box_from_designer)
                .collect::<Vec<_>>(),
        ))
    });

    if let Some(surfaces) = world.get_resource_mut::<EditorSurfaces>() {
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

    *world.resource_mut::<UiDesignerMount>() = mount;
    if dirty {
        world.resource::<FrameDemand>().request_frame();
    }
}

fn present_preview_document(
    world: &mut World,
    existing: Option<Entity>,
    asset: AssetId,
    document: CompiledUiDocument,
    reference_resolution: [f32; 2],
) -> Entity {
    let handle = Handle::new(asset);
    assert!(handle.set_loading());
    assert!(handle.set_loaded(document));
    if let Some(canvas) = existing {
        world.resource_mut::<UiDocumentStore>().remove(canvas);
        let component = world.get_component_mut::<UICanvas>(canvas).unwrap();
        component.document = handle;
        component.reference_resolution = reference_resolution;
        return canvas;
    }
    let canvas = world.spawn();
    world.add_component(
        canvas,
        UICanvas {
            document: handle,
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution,
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            clock: None,
        },
    );
    canvas
}

fn attach_external_stylesheets(state: &mut acacia_ui_mount::MountedUiInstance, stylesheets: &[Stylesheet]) {
    state.pending_css_keys.clear();
    state.css_handles.clear();
    state.css_asset_orders.clear();
    state.external_stylesheets = vec![None; stylesheets.len()];
    for (order, stylesheet) in stylesheets.iter().enumerate() {
        let handle = Handle::new(AssetId::new());
        assert!(handle.set_loading());
        assert!(handle.set_loaded(CascadingStyleSheets {
            stylesheet: stylesheet.clone(),
        }));
        state.css_asset_orders.insert(handle.id(), order);
        state.css_handles.push(handle);
    }
}

type LoadedPreview = Option<(AssetId, CompiledUiDocument, Vec<Stylesheet>, u64, Vec<String>)>;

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
    document: &CompiledUiDocument,
) -> Result<(Vec<String>, Vec<Stylesheet>), String> {
    let mut paths = Vec::new();
    let mut stylesheets = Vec::new();
    for href in document.stylesheet_links() {
        let Some(rel) = resolve_stylesheet_relative_path(doc_path, href) else {
            continue;
        };
        let css_file = project_root.join(&rel);
        let css = std::fs::read_to_string(&css_file)
            .map_err(|error| format!("cannot read linked stylesheet '{rel}': {error}"))?;
        let (stylesheet, _) = acacia_ui_style::parse_stylesheet_with_diagnostics(&css);
        paths.push(rel);
        stylesheets.push(stylesheet);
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

pub(super) fn element_box_from_designer(element: &DesignerElement) -> UiDesignerElementBox {
    UiDesignerElementBox {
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
            DesignerPosition::Static => UiDesignerPosition::Static,
            DesignerPosition::Relative => UiDesignerPosition::Relative,
            DesignerPosition::Absolute => UiDesignerPosition::Absolute,
        },
        insets: element.insets.map(length_to_bridge),
        size: element.size.map(length_to_bridge),
        paint_order: element.paint_order,
        depth: element.depth,
    }
}

pub(super) fn elements_from_bridge(boxes: &[UiDesignerElementBox]) -> Vec<DesignerElement> {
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
                UiDesignerPosition::Static => DesignerPosition::Static,
                UiDesignerPosition::Relative => DesignerPosition::Relative,
                UiDesignerPosition::Absolute => DesignerPosition::Absolute,
            },
            insets: entry.insets.map(length_from_bridge),
            size: entry.size.map(length_from_bridge),
            paint_order: entry.paint_order,
            depth: entry.depth,
        })
        .collect()
}

fn length_to_bridge(length: DesignerLength) -> UiDesignerLength {
    match length {
        DesignerLength::Auto => UiDesignerLength::Auto,
        DesignerLength::Px(px) => UiDesignerLength::Px(px),
        DesignerLength::Percent(pct) => UiDesignerLength::Percent(pct),
    }
}

fn length_from_bridge(length: UiDesignerLength) -> DesignerLength {
    match length {
        UiDesignerLength::Auto => DesignerLength::Auto,
        UiDesignerLength::Px(px) => DesignerLength::Px(px),
        UiDesignerLength::Percent(pct) => DesignerLength::Percent(pct),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use acacia_app::{App, FrameDemand, FrameRenderMode, FrameUpdateMode};
    use acacia_editor::session::EditorSession;
    use acacia_editor_host::session_thread::SessionThread;
    use acacia_editor_ui::surfaces::EditorSurfaces;
    use acacia_ui_mount::{MountedUiInstance, UICanvasMount, UiDocumentStore};

    use super::{UiDesignerMount, sync_designer_canvas};

    #[test]
    fn sync_designer_canvas_does_not_request_frame_when_mount_has_error() {
        crate::initialize_editor_registry();
        let mut app = App::new();
        app.world.register_component::<UICanvasMount>("UICanvasMount");
        let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
        demand.take_work();
        app.world.insert_resource(demand);

        let thread = SessionThread::spawn(EditorSession::default).unwrap();
        let session = thread.handle();
        let _ = thread.stop();
        app.world.insert_resource(session);

        let doc = acacia_editor_test_support::ui_documents::document(
            r#"<html><body><div id="ui-designer-canvas"></div></body></html>"#,
        );
        let host = app.world.spawn();
        let mounted = MountedUiInstance::new(Arc::new(doc), None);
        let target_element = mounted.element_handle("ui-designer-canvas").unwrap();
        let mut store = UiDocumentStore::new();
        store.insert(host, mounted);
        app.world.insert_resource(store);

        let alive_canvas = app.world.spawn();
        app.world.add_component(
            alive_canvas,
            UICanvasMount {
                host,
                element: target_element,
            },
        );
        app.world.insert_resource(UiDesignerMount {
            canvas: Some(alive_canvas),
            path: "assets/ui/hud.html".into(),
            stylesheets_applied: true,
            last_error: Some("load failed".into()),
            reference_resolution: [960.0, 448.0],
            ..UiDesignerMount::default()
        });

        let mut surfaces = EditorSurfaces::default();
        surfaces.ui_designer.request.active = true;
        surfaces.ui_designer.request.canvas_host = Some(host);
        surfaces.ui_designer.request.document_path = "assets/ui/hud.html".into();
        surfaces.ui_designer.request.reference_resolution = [960.0, 448.0];
        surfaces.ui_designer.snapshot.document_path = "assets/ui/hud.html".into();
        surfaces.ui_designer.snapshot.mount_error = Some("load failed".into());
        app.world.insert_resource(surfaces);

        sync_designer_canvas(&mut app.world);
        app.world.resource::<FrameDemand>().take_work();
        sync_designer_canvas(&mut app.world);

        assert!(!app.world.resource::<FrameDemand>().has_update_work());
    }
}
