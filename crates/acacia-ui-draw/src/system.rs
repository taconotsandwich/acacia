use std::collections::BTreeSet;

use super::*;
use acacia_ecs::{ComponentView, Resource};
use acacia_ui_mount::canvas::{RenderMode, UICanvasMount};
use acacia_ui_mount::components::UILayoutState;
use acacia_ui_mount::mounted::MountedUIInstance;
use acacia_ui_mount::presentation::{UIPlacementMark, presentation_placement_mark};
use acacia_ui_mount::systems::UIFrameContext;
use acacia_ui_mount::systems::mount::MountPlacement;
use acacia_ui_mount::{UIComputedStyle, UIElementImages};
use acacia_window::WindowId;

// ---------------------------------------------------------------------------
// Paint: depth-first traversal with borders and overflow clipping
// ---------------------------------------------------------------------------

pub fn ui_paint_system(world: &mut World) {
    // Editor-only selection highlight. Read (and copy out) before any mutable
    // world borrow below; absent for shipped games, so this is a no-op for them.
    let selection_highlight = selection_highlight(world);
    // The image masks `hit-test-alpha` reads are asked for here and built by
    // the upload, so they outlive a frame.
    if !world.resources().contains::<acacia_ui_paint::UIImageCoverage>() {
        world.insert_resource(acacia_ui_paint::UIImageCoverage::default());
    }
    if !world.resources().contains::<Painted>() {
        world.insert_resource(Painted::default());
    }
    if !world.resources().contains::<UIDocumentStore>() {
        let resources = world.resources();
        if let Some(mut list) = resources.borrow_mut::<UIOverlayDrawList>() {
            list.entries.clear();
        }
        if let Some(mut list) = resources.borrow_mut::<UIScreenCameraDrawList>() {
            list.entries.clear();
        }
        if let Some(mut list) = resources.borrow_mut::<UIWorldSpaceDrawList>() {
            list.entries.clear();
        }
        if let Some(mut painted) = resources.borrow_mut::<Painted>() {
            *painted = Painted::default();
        }
        return;
    }

    if world.resources().contains::<acacia_text::GlyphAtlas>() {
        world
            .resource_scope::<acacia_text::GlyphAtlas, _>(|world, mut atlas| {
                if world.resources().contains::<acacia_text::FontSystem>() {
                    world
                        .resource_scope::<acacia_text::FontSystem, _>(|world, mut fonts| {
                            super::draw::shape_draw_lists(world, &mut fonts, &mut atlas);
                            acacia_ui_mount::systems::text::refresh_document_glyph_uvs(world, &mut fonts, &mut atlas);
                        })
                        .expect("FontSystem presence checked");
                }
            })
            .expect("GlyphAtlas presence checked");
    }
    if world.resources().contains::<acacia_loader::AssetServer>() {
        world
            .resource_scope::<acacia_loader::AssetServer, _>(|world, server| {
                super::vector::resolve_vector_images(world, &server);
            })
            .expect("AssetServer presence checked");
    }
    if world.resources().contains::<acacia_ui_paint::UIImageCoverage>() {
        world
            .resource_scope::<acacia_ui_paint::UIImageCoverage, _>(|world, mut coverage| {
                let resources = world.resources();
                if let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() {
                    acacia_ui_mount::systems::geometry::coverage::share_coverage(
                        world,
                        store.iter_mut().map(|(_, state)| state),
                        &mut coverage,
                    );
                }
            })
            .expect("UIImageCoverage presence checked");
    }

    let frame_context = ui_frame_context(world);
    let resources = world.resources();
    let mut overlay_list = resources.borrow_mut::<UIOverlayDrawList>();
    let mut camera_list = resources.borrow_mut::<UIScreenCameraDrawList>();
    let mut world_list = resources.borrow_mut::<UIWorldSpaceDrawList>();
    let mut entries = EntryLists {
        overlay: overlay_list.as_deref_mut().map(|list| &mut list.entries),
        camera: camera_list.as_deref_mut().map(|list| &mut list.entries),
        world: world_list.as_deref_mut().map(|list| &mut list.entries),
    };
    entries.clear();
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };
    let mut painted = resources
        .borrow_mut::<Painted>()
        .expect("the paint keeps what it last drew from");
    let mut draw_list = resources.borrow_mut::<UIDrawList>();

    // A frame that changed nothing the last paint drew from would draw the
    // same batches, so they stay where they are. Each canvas's entry is still
    // written from the canvas, whose own settings mark no element.
    let drawn_from = DrawnFrom::read(world, &store, selection_highlight);
    if painted.is_held_by(draw_list.as_deref())
        && painted.drawn_from.as_ref() == Some(&drawn_from)
        && painted.settled(world, &store)
    {
        let windows = store.iter().filter(|(_, state)| state.mount.is_none());
        for ((&entity, state), canvas) in windows.zip(&mut painted.canvases) {
            canvas.entry = canvas_entry(entity, state, &frame_context, canvas.span);
            entries.push(state.render_mode, canvas.entry.clone());
        }
        entries.sort();
        return;
    }

    let views = UIWorldViews::new(world);

    // A mounted canvas is never drawn as an entry of its own over a whole
    // window: it belongs inside its host's paint, at its element, and one that
    // has no place there is drawn nowhere. The walk of the canvases the
    // windows hold borrows the placed ones from the store beside them.
    let (mut mounts, windows) = super::mount::Mounts::split(&mut store);
    let mut overlay_builder = DrawListBuilder::new();
    // Every canvas is drawn through a view of its own, built from the size it
    // was measured against. Canvases on different windows are measured against
    // different surfaces, so none of them can share one.
    let mut next_view_index = 0u32;
    let mut canvases = Vec::with_capacity(windows.len());

    for (entity, state) in windows {
        let mut roots = vec![state.root()];
        overlay_builder.begin_canvas(acacia_ui_paint::UIDrawEntryId {
            entity,
            view_index: next_view_index,
        });
        let batch_start = overlay_builder.batch_len();
        let surface = state.render_mode != RenderMode::ScreenSpaceOverlay;
        if surface {
            overlay_builder.push_layer(0.0, Vec::new());
        }

        super::mount::paint_canvas(&views, entity, state, &mut mounts, &mut overlay_builder, &mut roots);
        overlay_builder.flush();
        // Editor-only: append the selection outline into this canvas's batch
        // range so the GPU renderer replays it under the same per-mode transform
        // as the canvas content. A preview world mounts exactly one canvas, and
        // shipped games never carry the resource, so this stays a no-op for them.
        if let Some((rect, color, thickness)) = selection_highlight {
            overlay_builder.clip_to_root();
            overlay_builder.set_transform(None);
            push_selection_highlight(&mut overlay_builder, rect, color, thickness);
            overlay_builder.flush();
        }
        if surface {
            overlay_builder.pop_layer();
        }
        // A canvas whose batches ask to be drawn through a transform needs a
        // view matrix per transform, so a canvas owns a block of views rather
        // than one: its own, then one for each distinct transform it asked for.
        let span = Span {
            view_index: next_view_index,
            view_count: overlay_builder.canvas_view_count(),
            batch_start,
            batch_count: overlay_builder.batch_len() - batch_start,
        };
        next_view_index = next_view_index.saturating_add(span.view_count);
        let entry = canvas_entry(entity, state, &frame_context, span);
        entries.push(state.render_mode, entry.clone());
        canvases.push(PaintedCanvas {
            entry,
            span,
            roots,
            carried: Vec::new(),
        });
    }
    drop(mounts);
    drop(views);
    entries.sort();

    let list = overlay_builder.finish();
    painted.batches = list.batches.len();
    if let Some(existing) = draw_list.as_deref_mut() {
        *existing = list;
    }

    // The elements show what this paint drew: none of them waits for a paint,
    // and the opacities read here are the ones it drew with.
    {
        let mut layouts = world.component_view_mut::<UILayoutState>();
        let styles = world.component_view::<UIComputedStyle>();
        for PaintedCanvas { roots, carried, .. } in &mut canvases {
            all_painted(world, roots, |node| {
                if let Some(mut layout) = layouts.get_mut(node)
                    && layout.dirty().contains(DirtyFlags::PAINT_DIRTY)
                {
                    layout.clear(DirtyFlags::PAINT_DIRTY);
                }
                carried.extend(carried_opacity(&styles, node));
                true
            });
        }
    }
    painted.drawn_from = Some(drawn_from);
    painted.canvases = canvases;
}

/// The windows on which the next paint would draw something other than the
/// last one drew, asked once an update has settled every canvas.
///
/// The pixels behind an image are not looked at: whoever writes them says so.
/// An element that copies a runtime or render texture is the exception, which
/// nothing is told about, so a window that shows one is always among them.
pub fn changed_windows(world: &World) -> BTreeSet<WindowId> {
    let mut changed = BTreeSet::new();
    let painted = world.get_resource::<Painted>();
    let drawn = painted.as_deref().and_then(|painted| painted.drawn_from.as_ref());
    let Some(store) = world.get_resource::<UIDocumentStore>() else {
        changed.extend(drawn.iter().flat_map(|drawn| drawn.windows()));
        return changed;
    };
    let now = DrawnFrom::read(world, &store, selection_highlight(world));
    let list = world.get_resource::<UIDrawList>();
    let Some((painted, drawn)) = painted
        .as_deref()
        .filter(|painted| painted.is_held_by(list.as_deref()))
        .zip(drawn)
    else {
        changed.extend(now.windows());
        return changed;
    };
    if now.highlight != drawn.highlight {
        changed.extend(now.windows().chain(drawn.windows()));
    }
    // A canvas that differs shows on the window it is on now, and leaves the
    // one it was drawn on.
    let left = |of: &DrawnFrom, than: &DrawnFrom| -> Vec<WindowId> {
        let differs = of.canvases.iter().filter(|canvas| !than.canvases.contains(canvas));
        differs.map(|canvas| canvas.window).collect()
    };
    changed.extend(left(&now, drawn));
    changed.extend(left(drawn, &now));
    let frame_context = ui_frame_context(world);
    let layouts = world.component_view::<UILayoutState>();
    let styles = world.component_view::<UIComputedStyle>();
    for canvas in &painted.canvases {
        let entity = canvas.entry.entity;
        let same_entry = store
            .get(entity)
            .is_some_and(|state| canvas_entry(entity, state, &frame_context, canvas.span) == canvas.entry);
        if !same_entry || !canvas.settled(world, &layouts, &styles) {
            changed.insert(canvas.entry.target_window);
        }
    }
    if let Some(images) = world.get_resource::<UIElementImages>() {
        let shown_by = images.canvases().filter_map(|canvas| store.get(canvas));
        changed.extend(shown_by.map(|state| state.target_window));
    }
    changed
}

/// The outline the editor asks for, absent in a shipped game.
fn selection_highlight(world: &World) -> Option<([f32; 4], Color, f32)> {
    world
        .get_resource::<UIDebugHighlight>()
        .and_then(|highlight| highlight.rect.map(|rect| (rect, highlight.color, highlight.thickness)))
}

/// The views a window canvas owns and the batches it drew, in the frame's
/// draw list.
#[derive(Clone, Copy)]
struct Span {
    view_index: u32,
    view_count: u32,
    batch_start: usize,
    batch_count: usize,
}

/// The entry of the window canvas `entity`, which drew `span`.
fn canvas_entry(
    entity: Entity,
    state: &MountedUIInstance,
    frame_context: &UIFrameContext,
    span: Span,
) -> UICanvasDrawEntry {
    let layout_size = state.last_layout_size.unwrap_or_else(|| match state.render_mode {
        RenderMode::WorldSpace => [
            (state.world_size[0] * state.pixels_per_unit).max(1.0),
            (state.world_size[1] * state.pixels_per_unit).max(1.0),
        ],
        RenderMode::ScreenSpaceOverlay | RenderMode::ScreenSpaceCamera => state.reference_resolution,
    });
    UICanvasDrawEntry {
        entity,
        target_window: state.target_window,
        sort_layer: state.sort_layer,
        sort_order: state.sort_order,
        // A world canvas is placed by its own transform, not by a camera.
        target_camera: match state.render_mode {
            RenderMode::WorldSpace => None,
            RenderMode::ScreenSpaceOverlay | RenderMode::ScreenSpaceCamera => state.target_camera,
        },
        world_placement: state.world_placement,
        view_index: span.view_index,
        view_count: span.view_count,
        layout_size,
        screen_rect: canvas_screen_rect(state, frame_context),
        pixels_per_unit: state.pixels_per_unit,
        world_size: state.world_size,
        depth_test: state.depth_test,
        face_camera: state.face_camera,
        batch_start: span.batch_start,
        batch_count: span.batch_count,
    }
}

/// The frame's entry lists, one per render mode, each absent when the world
/// holds no list for its mode.
struct EntryLists<'a> {
    overlay: Option<&'a mut Vec<UICanvasDrawEntry>>,
    camera: Option<&'a mut Vec<UICanvasDrawEntry>>,
    world: Option<&'a mut Vec<UICanvasDrawEntry>>,
}

impl EntryLists<'_> {
    fn each(&mut self) -> impl Iterator<Item = &mut Vec<UICanvasDrawEntry>> {
        [&mut self.overlay, &mut self.camera, &mut self.world]
            .into_iter()
            .filter_map(|list| list.as_deref_mut())
    }

    fn clear(&mut self) {
        self.each().for_each(Vec::clear);
    }

    fn push(&mut self, mode: RenderMode, entry: UICanvasDrawEntry) {
        let list = match mode {
            RenderMode::ScreenSpaceOverlay => &mut self.overlay,
            RenderMode::ScreenSpaceCamera => &mut self.camera,
            RenderMode::WorldSpace => &mut self.world,
        };
        if let Some(list) = list {
            list.push(entry);
        }
    }

    fn sort(&mut self) {
        self.each()
            .for_each(|list| list.sort_by_key(|entry| (entry.sort_layer, entry.sort_order)));
    }
}

/// What the last paint left, kept so that a frame which changes nothing it
/// drew from keeps its batches.
#[derive(Default)]
struct Painted {
    /// `None` until a paint has drawn.
    drawn_from: Option<DrawnFrom>,
    /// The window canvases, in the order the store holds them.
    canvases: Vec<PaintedCanvas>,
    /// How many batches it left in the draw list.
    batches: usize,
}

/// One window canvas as the last paint drew it.
struct PaintedCanvas {
    entry: UICanvasDrawEntry,
    span: Span,
    /// Its root, and the root of every canvas drawn as part of it.
    roots: Vec<Entity>,
    /// The opacity the compositor carried for each element that had one, in
    /// the order [`all_painted`] visits them.
    carried: Vec<(Entity, u32)>,
}

impl Resource for Painted {}

impl Painted {
    /// Whether `list` still holds the batches the paint left there: another
    /// list put in its place holds none of them.
    fn is_held_by(&self, list: Option<&UIDrawList>) -> bool {
        list.is_none_or(|list| list.batches.len() == self.batches)
    }

    /// Whether every canvas is [settled](PaintedCanvas::settled). No element
    /// is visited when no canvas counts a mark the paint waits on and no
    /// opacity is or was carried.
    fn settled(&self, world: &World, store: &UIDocumentStore) -> bool {
        let waited = DirtyFlags::PAINT_DIRTY | DirtyFlags::SEMANTICS_DIRTY;
        if self.canvases.iter().all(|canvas| canvas.carried.is_empty())
            && store
                .iter()
                .all(|(_, state)| !state.any_dirty(world, waited) && !state.any_composited())
        {
            return true;
        }
        let layouts = world.component_view::<UILayoutState>();
        let styles = world.component_view::<UIComputedStyle>();
        self.canvases
            .iter()
            .all(|canvas| canvas.settled(world, &layouts, &styles))
    }
}

impl PaintedCanvas {
    /// Whether every element the paint walked is as it drew it: none waits
    /// for a paint, none was marked since its canvas's semantic tree was
    /// derived, and the compositor carries the opacities it drew with.
    ///
    /// A mark made before the tree was derived moved the canvas's revision,
    /// which [`DrawnFrom`] holds.
    fn settled(
        &self,
        world: &World,
        layouts: &ComponentView<'_, UILayoutState>,
        styles: &ComponentView<'_, UIComputedStyle>,
    ) -> bool {
        let mut carried = self.carried.iter();
        let unmarked = all_painted(world, &self.roots, |node| {
            let marked = layouts.get(node).is_some_and(|layout| {
                layout
                    .dirty()
                    .intersects(DirtyFlags::PAINT_DIRTY | DirtyFlags::SEMANTICS_DIRTY)
            });
            !marked && carried_opacity(styles, node).is_none_or(|now| carried.next() == Some(&now))
        });
        unmarked && carried.next().is_none()
    }
}

/// The opacity the compositor carries for `node`, when it carries one. A
/// moving opacity is written there without a mark on the element.
fn carried_opacity(styles: &ComponentView<'_, UIComputedStyle>, node: Entity) -> Option<(Entity, u32)> {
    let opacity = styles.get(node)?.compositor_opacity()?;
    Some((node, opacity.to_bits()))
}

/// Visit every node under `roots` until `visit` refuses one, and say whether
/// it refused none.
fn all_painted(world: &World, roots: &[Entity], mut visit: impl FnMut(Entity) -> bool) -> bool {
    let children = world.component_view::<acacia_ecs::Children>();
    let mut stack = roots.to_vec();
    while let Some(node) = stack.pop() {
        if !visit(node) {
            return false;
        }
        if let Some(kids) = children.get(node) {
            stack.extend(kids.0.iter().copied());
        }
    }
    true
}

/// What a paint draws from that no mark on an element says: the canvases
/// there are, what each one's elements last settled on, and the outline the
/// editor asks for.
#[derive(PartialEq)]
struct DrawnFrom {
    highlight: Option<([f32; 4], Color, f32)>,
    canvases: Vec<CanvasDrawnFrom>,
}

#[derive(PartialEq)]
struct CanvasDrawnFrom {
    canvas: Entity,
    /// The window it is drawn on.
    window: WindowId,
    /// Moves when an element of the canvas was marked before its semantic
    /// tree was derived, a box of it came out different, the canvas sits
    /// elsewhere on its window or it mounts another document.
    mark: UIPlacementMark,
    /// A camera or world canvas is drawn into a surface of its own.
    surface: bool,
    /// The element the canvas is mounted at, and where that element is.
    mount: Option<(UICanvasMount, Option<MountPlacement>)>,
    popup_viewport: [f32; 4],
}

impl DrawnFrom {
    fn read(world: &World, store: &UIDocumentStore, highlight: Option<([f32; 4], Color, f32)>) -> Self {
        let canvases = store
            .iter()
            .map(|(&canvas, state)| CanvasDrawnFrom {
                canvas,
                window: state.target_window,
                mark: presentation_placement_mark(world, state),
                surface: state.render_mode != RenderMode::ScreenSpaceOverlay,
                mount: state.mount.map(|mount| (mount.target, mount.placement)),
                popup_viewport: state.popup_viewport(),
            })
            .collect();
        Self { highlight, canvases }
    }

    fn windows(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.canvases.iter().map(|canvas| canvas.window)
    }
}
