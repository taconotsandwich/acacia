//! The mounted half of a UI document.
//!
//! A UI `NodeAsset` (`UINodeDocument`) is what the author wrote: immutable,
//! shareable, and the same for every canvas that mounts it. A
//! [`MountedUIInstance`] is what one canvas made of it: live ECS element and
//! text entities parented under the canvas entity via
//! [`acacia_ecs::Parent`]/[`acacia_ecs::Children`], paired with the canvas's
//! layout tree, visual order, paint list, popups, semantics, and interaction
//! state.

pub mod collection;
pub mod compiled;
mod damage;
mod default_summary;
use compiled::{MountSeed, UIBinding, UICollectionView, UIDeclarations, UIItemTemplate, UITextSlot};
pub mod generated;
pub mod interaction;
mod keyed;
pub(crate) mod keyed_focus;
pub(crate) mod picker;
pub mod project;
mod prompt_image;
pub use prompt_image::UIPromptSync;
pub(crate) mod resolve_urls;
mod select;
mod selection;
pub(crate) mod svg_shape;
pub use svg_shape::parse_svg_view_box;
mod table;
mod template_dom;
mod tooltip;
pub mod tree;
mod values;
pub mod virtual_list;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_DOCUMENT_INSTANCE: AtomicU64 = AtomicU64::new(1);

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, ClockId, Entity, Rect};
use acacia_ecs::{Resource, World};
use acacia_loader::Handle;
use acacia_node::NodeAsset;
use acacia_text::{ShapedText, TextComposition, TextFieldState, TextSelection};
use acacia_ui_api::{UIDocumentInstanceId, UIPropertyId};
use acacia_ui_core::node_document::{UIBindingTarget, UINodeDocument, UINodeDocumentError};
use acacia_ui_layout::{DirtyFlags, LayoutTree, VisualOrder};
use acacia_ui_paint::PaintList;
use acacia_ui_style::{ComputedStyle, Stylesheet};

use crate::canvas_state::{InlineLayoutState, TextMeasureKey};
use crate::components::{UIControlState, UIElement, UILayoutState, UIText};
use crate::css_loader::CascadingStyleSheets;
use crate::ecs_dom::{UIWorldViews, collect_pre_order};
use crate::geometry_cache::GeometryCache;
use crate::popup::{TooltipHover, UIPopupLayer};
use crate::semantics::UISemanticTree;
use crate::systems::scroll::ScrollbarGrab;
use crate::systems::{UIFocusModality, UIFocusScopeFrame};
use interaction::{DragState, PendingTextSelection, SplitGrab, TypedField};

pub use crate::components::{SelectionStyle, UIHandleRefusal, VectorImageSource};
pub use collection::{UICollectionChange, UICollectionRecord};
pub use values::{MountedSelection, UISelectionKey};

/// `length` layout pixels moved to the nearest whole device pixel, at
/// `device_ratio` device pixels per layout pixel.
pub(crate) fn on_device_pixels(length: f32, device_ratio: f32) -> f32 {
    (length * device_ratio).round() / device_ratio
}

/// How far above and below its baseline a line `line_height` tall reaches
/// around text that reaches `ascent` above it and `descent` below (CSS 2.1
/// §10.8.1).
pub(crate) fn line_span(ascent: f32, descent: f32, line_height: f32, device_ratio: f32) -> [f32; 2] {
    let [ascent, descent] = [ascent, descent].map(|length| on_device_pixels(length, device_ratio));
    let half_leading = (line_height - (ascent + descent)) * 0.5;
    [ascent + half_leading, descent + half_leading]
}

/// The line height in pixels of text `font_size` tall styled `style`, at
/// `device_ratio` device pixels per layout pixel.
pub(crate) fn line_height_in(
    fonts: &acacia_text::FontMetricsSource,
    style: &ComputedStyle,
    font_size: f32,
    device_ratio: f32,
) -> f32 {
    use acacia_text::FontMetrics;

    let metrics = fonts.unit_metrics(&style.font_family, style.font_weight, style.font_style);
    style
        .line_height
        .resolve_on_device_pixels(font_size, metrics, device_ratio)
}

/// The width in pixels of one `ch` of text `font_size` tall styled `style`.
pub(crate) fn character_width_in(fonts: &acacia_text::FontMetricsSource, style: &ComputedStyle, font_size: f32) -> f32 {
    use acacia_text::FontMetrics;

    let metrics = fonts.unit_metrics(&style.font_family, style.font_weight, style.font_style);
    metrics.zero_advance.unwrap_or(0.5) * font_size
}

/// One canvas's mounted document.
pub struct MountedUIInstance {
    /// Canvas entity that owns this mounted document.
    pub canvas: Entity,
    /// Root UI element entity of this mounted document (child of [`Self::canvas`]).
    pub(crate) root: Entity,
    /// Authored element and text entities spawned from [`Self::document`], in
    /// document pre-order.
    pub(crate) authored_nodes: Vec<Entity>,
    /// Authored direct children of each collection view entity before any
    /// projected items are appended.
    pub(crate) authored_children: HashMap<Entity, Vec<Entity>>,
    /// The `NodeAsset` this instance mounted. Shared, and never written.
    pub document: Arc<NodeAsset>,
    /// Validated UI document decoded from [`Self::document`].
    pub ui_document: Arc<UINodeDocument>,
    pub text_slots: Vec<UITextSlot>,
    /// What scripts may write. Shared, and never written.
    pub declarations: Arc<UIDeclarations>,
    pub bound_elements: Vec<UIBinding>,
    pub item_templates: Arc<[UIItemTemplate]>,
    pub collection_views: Arc<[UICollectionView]>,
    pub tables: Vec<compiled::UITable>,
    /// Monotonic epoch incremented on each full layout scaffold rebuild.
    scaffold_epoch: u64,
    pub(crate) style_dirty_stack: Vec<Entity>,
    /// What each collection the document projects currently holds, and where
    /// each record's ECS subtree stands.
    pub(crate) collections: collection::UICollections,
    /// Identity of this mounted document instance. Preserved across in-place
    /// document reloads and freshly allocated on mount of another document.
    document_instance: UIDocumentInstanceId,
    /// Mount generation of this canvas (bumped when replacing its document).
    pub generation: u32,
    pub(crate) pending_scroll_anchors: Option<Vec<crate::systems::scroll::anchor::ScrollAnchor>>,
    pub layout_tree: LayoutTree,
    pub(crate) placements: crate::systems::layout::geometry::PlacementState,
    /// The visual order every box's children are traversed in, derived from
    /// their `order`.
    pub visual_order: VisualOrder,
    pub paint_list: PaintList,
    /// Display scale the glyph placement in `UITextState` was resolved at.
    pub atlas_scale: f32,
    /// Device pixels per layout pixel on the window the canvas is drawn on.
    pub(crate) device_ratio: f32,
    /// Atlas placement revision used by stored glyph UVs and text geometry.
    pub atlas_placement_revision: u64,
    /// Measure-time shaping cache keyed by entity, width bucket, and shaping
    /// inputs.
    pub measure_cache: HashMap<TextMeasureKey, ShapedText>,
    /// The `measure_cache` keys the running layout pass looked up or stored.
    /// When the pass ends, an entity that used any key keeps only the keys it
    /// used, so a label whose text, style or width keeps changing holds the
    /// shapes of its last pass and not one per value it ever had.
    pub(crate) measure_uses: HashSet<TextMeasureKey>,
    /// Anonymous inline-formatting contexts and their per-entity fragments.
    pub inline_layout: InlineLayoutState,
    /// The anonymous tables around table parts no table box holds.
    pub(crate) anonymous_tables: crate::systems::layout::anonymous_tables::AnonymousTables,
    /// Image alpha masks used for `hit-test-alpha`.
    pub(crate) image_coverage: acacia_ui_paint::UICoverageMasks,
    pub(crate) pending_layout_structure: std::collections::BTreeSet<Entity>,
    pub structural_readers: crate::systems::style::RelationIndex,
    /// The cascade, in tree order.
    pub stylesheets: Vec<Stylesheet>,
    /// For each `<link rel="stylesheet">`, in tree order, its slot in
    /// `external_css_keys` and `external_stylesheets`.
    pub stylesheet_link_slots: Vec<Option<usize>>,
    /// Catalog key of the document that produced this state.
    pub document_key: Option<String>,
    /// Full, deduplicated set of resolved external stylesheet keys authored by
    /// the document.
    pub external_css_keys: Vec<String>,
    /// External stylesheet catalog keys awaiting asset request.
    pub pending_css_keys: Vec<String>,
    /// Requested `CascadingStyleSheets` handles awaiting load.
    pub css_handles: Vec<Handle<CascadingStyleSheets>>,
    /// Stable slot in `external_stylesheets` for each requested external asset.
    pub css_asset_orders: HashMap<AssetId, usize>,
    /// Loaded external sheets, one slot for each of `external_css_keys`.
    pub external_stylesheets: Vec<Option<Stylesheet>>,
    pub needs_full_rebuild: bool,
    pub last_layout_size: Option<[f32; 2]>,
    /// Surface the styles were last resolved against.
    pub last_style_environment: Option<acacia_ui_style::MediaEnvironment>,
    /// The fonts `ch` and `ex` were last measured in.
    pub(crate) font_metrics: acacia_text::FontMetricsSource,
    pub render_mode: crate::canvas::RenderMode,
    pub scale_mode: crate::canvas::CanvasScaleMode,
    /// Logical pixels per CSS pixel (1/96 inch) on the window the canvas draws on.
    pub physical_size_scale: f32,
    pub target_window: acacia_window::WindowId,
    pub sort_layer: SortLayer,
    pub sort_order: SortOrder,
    /// Camera entity for `ScreenSpaceCamera` mode.
    pub target_camera: Option<Entity>,
    /// Placement entity for `WorldSpace` mode.
    pub world_placement: Option<Entity>,
    pub reference_resolution: [f32; 2],
    pub screen_match_mode: crate::canvas::CanvasScreenMatchMode,
    pub match_width_or_height: f32,
    pub pixels_per_unit: f32,
    pub world_size: [f32; 2],
    pub depth_test: bool,
    pub face_camera: bool,
    /// Clock domain driving animations, transitions, and motion on this canvas.
    pub clock: ClockId,
    /// Host element mount state when this canvas is mounted inside another canvas.
    pub mount: Option<crate::systems::mount::CanvasMount>,
    /// Per-entity geometry cache for incremental paint updates.
    pub geometry_cache: GeometryCache,
    /// Open popups projected by this canvas.
    pub popups: UIPopupLayer,
    /// Derived boxes for `::before` and `::after`.
    pub generated: generated::GeneratedBoxes,
    /// Entity the pointer is over, or `None`.
    pub hovered_node: Option<Entity>,
    /// Root-to-deepest ancestor chain currently hovered.
    pub hovered_chain: Vec<Entity>,
    /// Control entity that currently holds keyboard focus, or `None`.
    pub focused_node: Option<Entity>,
    pub logical_focus: Option<keyed_focus::CollectionFocus>,
    pub(crate) pending_selections: Vec<keyed::PendingSelection>,
    /// Text fields whose selection moved since selection changes were last
    /// published.
    pub(crate) pending_text_selections: Vec<PendingTextSelection>,
    /// `<details>` entities whose `open` state flipped since `toggle` events
    /// were last published.
    pub(crate) pending_details_toggles: Vec<(Entity, bool)>,
    pub(crate) pending_focus: Option<keyed_focus::PendingFocus>,
    /// Latest published focus arrival target.
    pub(crate) focus_arrival: std::sync::Mutex<Option<Entity>>,
    /// Whether seated focus should display a focus indicator.
    pub focus_visible: bool,
    /// What moved focus to where it is.
    pub focus_modality: UIFocusModality,
    /// Modal focus scopes, innermost last.
    pub focus_scopes: Vec<UIFocusScopeFrame>,
    /// Element a modal scope on another canvas took focus from, which focus
    /// goes back to once that scope goes away.
    pub(crate) set_aside_focus: Option<Entity>,
    /// Clipboard read the focused text input is waiting for, if any.
    pub pending_paste: Option<crate::canvas_state::UIPendingPaste>,
    /// Focused field currently being typed into.
    pub(crate) typed_field: Option<TypedField>,
    /// What the focused text field last committed.
    pub(crate) focused_field_commit: Option<interaction::FocusedFieldCommit>,
    /// Commit made as focus left a field.
    pub(crate) pending_field_commit: Option<interaction::FieldCommit>,
    /// Active slider drag commit state.
    pub slider_drag_commit: Option<interaction::SliderDragCommit>,
    /// Element the last click on this canvas landed on.
    pub last_click: Option<Entity>,
    /// Button entity Space went down on.
    pub space_activation: Option<Entity>,
    /// Defaults of cancelable events waiting for listener dispatch.
    pub held_defaults: Vec<interaction::HeldDefault>,
    pub(crate) dispatch_queue: Arc<crate::action_events::dispatch::DispatchQueue>,
    /// Entities despawned since the last gesture sync so `acacia-input` forgets them.
    pub forgotten_gesture_nodes: Vec<Entity>,
    /// Drag state followed by this canvas.
    pub drag: DragState,
    /// Scrollbar currently held by a pointer.
    pub scrollbar_grab: Option<ScrollbarGrab>,
    /// Scrollbar currently hovered.
    pub(crate) scrollbar_hover: Option<(Entity, crate::systems::scroll::bar::BarHover)>,
    pub split_grabs: Vec<SplitGrab>,
    /// Per-scroll-container wheel gesture memory.
    pub(crate) wheel_boxes: crate::systems::scroll::wheel::WheelBoxes,
    /// Scroll motion start/stop commands queued without `&World` access.
    pub(crate) pending_scroll_motions: Vec<crate::systems::scroll::wheel::PendingScrollMotion>,
    /// Latest elapsed time observed on this instance's clock.
    pub(crate) scroll_clock_secs: f64,
    /// Tooltip whose anchor the pointer is resting on.
    pub tooltip_hover: Option<TooltipHover>,
    /// Input picker popup for color/date/time controls.
    pub(crate) input_picker: Option<crate::systems::controls::picker::InputPicker>,
    /// Active file dialog request, if any.
    pub(crate) file_dialog: Option<(Entity, crate::systems::controls::file::FileDialog)>,
    /// Caret blink state for the focused field.
    pub caret_blink: crate::systems::caret::CaretBlink,
    /// Last committed values for each document binding slot.
    pub bindings: Vec<Option<crate::presentation::UIBindingValue>>,
    /// Derived semantic tree of this canvas.
    semantics: UISemanticTree,
    /// Monotonic revision bumped on semantic derivation and binding commits.
    pub presentation_revision: u64,
    /// Cached parsed selector lists for queries against this canvas.
    pub selectors: select::SelectorCache,
}

impl MountedUIInstance {
    /// Spawn `document`'s ECS element and text entities under `canvas`, with
    /// style, layout and paint left to be computed.
    pub fn mount(world: &mut World, canvas: Entity, document: Arc<NodeAsset>, document_key: Option<&str>) -> Self {
        Self::try_mount(world, canvas, document, document_key).expect("validated UI NodeAsset")
    }

    /// Decode and mount `document` under `canvas`, refusing non-UI or malformed
    /// `NodeAsset` payloads.
    pub fn try_mount(
        world: &mut World,
        canvas: Entity,
        document: Arc<NodeAsset>,
        document_key: Option<&str>,
    ) -> Result<Self, UINodeDocumentError> {
        let ui_document = Arc::new(UINodeDocument::from_node_asset(&document)?);
        Ok(Self::mount_parsed(world, canvas, document, ui_document, document_key))
    }

    /// Mount an already-decoded [`UINodeDocument`] alongside its backing [`NodeAsset`].
    pub(crate) fn mount_parsed(
        world: &mut World,
        canvas: Entity,
        document: Arc<NodeAsset>,
        ui_document: Arc<UINodeDocument>,
        document_key: Option<&str>,
    ) -> Self {
        let seed = MountSeed::spawn_from_node_document(world, canvas, &ui_document, document_key);
        let stylesheet_links = ui_document.stylesheet_links().len();
        let node_count = seed.authored_nodes.len();
        let mut instance = Self {
            canvas,
            root: seed.root,
            authored_nodes: seed.authored_nodes,
            authored_children: seed.authored_children,
            scaffold_epoch: 0,
            style_dirty_stack: Vec::with_capacity(node_count),
            bindings: vec![None; seed.declarations.binding_slots.len()],
            collections: collection::UICollections::of(&seed.collection_views),
            text_slots: seed.text_slots,
            declarations: Arc::new(seed.declarations),
            bound_elements: seed.bindings,
            item_templates: seed.item_templates.into(),
            collection_views: seed.collection_views.into(),
            tables: seed.tables,
            document,
            ui_document,
            document_instance: UIDocumentInstanceId::new(NEXT_DOCUMENT_INSTANCE.fetch_add(1, Ordering::Relaxed)),
            generation: 1,
            pending_scroll_anchors: None,
            layout_tree: LayoutTree::new(),
            placements: crate::systems::layout::geometry::PlacementState::default(),
            visual_order: VisualOrder::default(),
            paint_list: PaintList::new(),
            atlas_scale: 1.0,
            device_ratio: 1.0,
            atlas_placement_revision: 0,
            measure_cache: HashMap::new(),
            measure_uses: HashSet::new(),
            inline_layout: InlineLayoutState::default(),
            anonymous_tables: Default::default(),
            image_coverage: Default::default(),
            pending_layout_structure: Default::default(),
            structural_readers: Default::default(),
            stylesheet_link_slots: vec![None; stylesheet_links],
            stylesheets: seed.stylesheets,
            document_key: document_key.map(str::to_owned),
            external_css_keys: Vec::new(),
            pending_css_keys: Vec::new(),
            css_handles: Vec::new(),
            css_asset_orders: HashMap::new(),
            external_stylesheets: Vec::new(),
            needs_full_rebuild: true,
            last_layout_size: None,
            last_style_environment: None,
            font_metrics: acacia_text::FontMetricsSource::default(),
            render_mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: crate::canvas::CanvasScaleMode::ConstantPixelSize,
            physical_size_scale: 1.0,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution: [800.0, 600.0],
            screen_match_mode: crate::canvas::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: ClockId::REAL,
            mount: None,
            geometry_cache: GeometryCache::new(),
            popups: UIPopupLayer::default(),
            generated: generated::GeneratedBoxes::default(),
            hovered_node: None,
            hovered_chain: Vec::new(),
            focused_node: None,
            logical_focus: None,
            pending_selections: Vec::new(),
            pending_text_selections: Vec::new(),
            pending_details_toggles: Vec::new(),
            pending_focus: None,
            focus_arrival: std::sync::Mutex::new(None),
            focus_visible: false,
            focus_modality: UIFocusModality::default(),
            focus_scopes: Vec::new(),
            set_aside_focus: None,
            pending_paste: None,
            typed_field: None,
            focused_field_commit: None,
            pending_field_commit: None,
            slider_drag_commit: None,
            last_click: None,
            space_activation: None,
            held_defaults: Vec::new(),
            dispatch_queue: Default::default(),
            forgotten_gesture_nodes: Vec::new(),
            drag: DragState::default(),
            scrollbar_grab: None,
            scrollbar_hover: None,
            split_grabs: Vec::new(),
            wheel_boxes: BTreeMap::new(),
            pending_scroll_motions: Vec::new(),
            scroll_clock_secs: 0.0,
            tooltip_hover: None,
            input_picker: None,
            file_dialog: None,
            caret_blink: Default::default(),
            semantics: UISemanticTree::default(),
            presentation_revision: 0,
            selectors: select::SelectorCache::default(),
        };
        // An unwritten hidden binding starts hidden so an element guarded by
        // `acacia-bind-hidden` never flashes visible on the first frame.
        let hidden_bound: Vec<Entity> = instance
            .bound_elements
            .iter()
            .filter(|binding| binding.target == UIBindingTarget::Property(UIPropertyId::HIDDEN))
            .map(|binding| binding.element)
            .collect();
        for element in hidden_bound {
            instance.set_hidden_slot(world, element, true);
        }
        let authored = instance.authored_nodes.clone();
        instance.refresh_svg_shape_paths(world, &authored);
        for &entity in authored.iter() {
            instance.sync_tooltip_node(world, entity);
            instance.sync_default_summary(world, entity);
        }
        if world.is_alive(canvas) {
            let mut collection_ids = Vec::new();
            for view in instance.collection_views.iter() {
                if !collection_ids.contains(&view.collection) {
                    collection_ids.push(view.collection);
                }
            }
            world.insert(
                canvas,
                crate::components::UICanvasBindings::new(instance.bindings.len()),
            );
            world.insert(canvas, crate::components::UICanvasCollections::new(collection_ids));
        }
        crate::systems::controls::radio::initialize(world, &mut instance);
        crate::systems::controls::panels::initialize(world, &mut instance);
        let nodes = collect_pre_order(world, instance.root());
        crate::systems::controls::initialize_values(world, &mut instance, &nodes);
        instance
    }

    /// Despawn every ECS element, text entity, and detached template prototype
    /// belonging to this mounted document (triggering entity listener cleanup
    /// automatically).
    pub fn unmount(&self, world: &mut World) {
        if world.is_alive(self.root) {
            world.despawn_recursive(self.root);
        }
        for template in self.item_templates.iter() {
            if world.is_alive(template.root) {
                world.despawn_recursive(template.root);
            }
        }
    }

    /// Canvas entity that owns this mount.
    pub fn canvas(&self) -> Entity {
        self.canvas
    }

    /// The `NodeAsset` this instance mounted.
    pub fn document(&self) -> &NodeAsset {
        &self.document
    }

    /// The decoded UI document this instance mounted.
    pub fn ui_document(&self) -> &UINodeDocument {
        &self.ui_document
    }

    /// Root element entity of this mounted document.
    pub fn root(&self) -> Entity {
        self.root
    }

    /// Mount generation of this canvas.
    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// Identity of this mounted document instance.
    pub fn document_instance(&self) -> UIDocumentInstanceId {
        self.document_instance
    }

    /// Adopt the document instance identity of the mount this replaces and
    /// advance the mount generation.
    pub(crate) fn adopt_identity_of(&mut self, previous: &MountedUIInstance) {
        self.document_instance = previous.document_instance;
        self.generation = previous
            .generation
            .checked_add(1)
            .expect("UI mount generation exhausted");
    }

    /// Validate that `entity` is a live UI entity mounted by this canvas.
    pub fn resolve(&self, world: &World, entity: Entity) -> Result<Entity, UIHandleRefusal> {
        if world.is_alive(entity) {
            let belongs = world
                .get::<UIElement>(entity)
                .is_some_and(|el| el.canvas == self.canvas)
                || world
                    .get::<UIText>(entity)
                    .is_some_and(|text| text.canvas == self.canvas);
            if belongs {
                Ok(entity)
            } else {
                Err(UIHandleRefusal::ForeignInstance)
            }
        } else if world.is_stale_entity(entity) {
            Err(UIHandleRefusal::Stale)
        } else {
            Err(UIHandleRefusal::ForeignInstance)
        }
    }

    /// Identity of the authored element addressed as `authored_id`, by its
    /// `acacia-id` or its HTML `id`.
    pub fn element_handle(&self, world: &World, authored_id: &str) -> Option<Entity> {
        self.find_authored_node(world, authored_id)
    }

    /// Address a template-local element within one keyed record of a view.
    pub fn collection_item_handle(
        &self,
        world: &World,
        view: Entity,
        key: &UISelectionKey,
        authored_id: &str,
    ) -> Option<Entity> {
        let element = self.resolve(world, view).ok()?;
        let views = UIWorldViews::new(world);
        let element = crate::systems::controls::select::popup(views.tree(self), element).unwrap_or(element);
        let index = self.collection_views.iter().position(|view| view.element == element)?;
        let projection = self.collections.projection(index)?;
        let item = &projection.mounted[projection.item_of(key)?].1;
        item.nodes.iter().copied().find(|&node| {
            world
                .get::<UIElement>(node)
                .is_some_and(|el| el.local_id.as_deref() == Some(authored_id) || el.id.as_deref() == Some(authored_id))
        })
    }

    /// Authored entity addressed by `authored_id` (`acacia-id` or `id`).
    pub fn find_authored_node(&self, world: &World, authored_id: &str) -> Option<Entity> {
        self.authored_nodes.iter().copied().find(|&entity| {
            world
                .get::<UIElement>(entity)
                .is_some_and(|el| el.local_id.as_deref() == Some(authored_id) || el.id.as_deref() == Some(authored_id))
        })
    }

    /// Live element in this document matching `id` by `acacia-id` or HTML `id`,
    /// covering authored, projected, and dynamically created elements.
    pub fn get_element_by_id(&self, world: &World, id: &str) -> Option<Entity> {
        if id.is_empty() {
            return None;
        }
        if let Some(found) = self.find_authored_node(world, id) {
            return Some(found);
        }
        let views = UIWorldViews::new(world);
        let tree = views.tree(self);
        tree.pre_order().into_iter().find(|&entity| {
            views.elements.get(entity).is_some_and(|el| {
                el.local_id.as_deref() == Some(id) || el.id.as_deref() == Some(id) || el.own_attribute("id") == Some(id)
            })
        })
    }

    /// Every authored id the document addresses, mapped to its handle.
    pub fn authored_handles(&self, world: &World) -> HashMap<String, Entity> {
        let mut handles = HashMap::new();
        for &entity in &self.authored_nodes {
            let Some(el) = world.get::<UIElement>(entity) else {
                continue;
            };
            for name in [&el.local_id, &el.id].into_iter().flatten() {
                if !handles.contains_key(name.as_str()) {
                    handles.insert(name.clone(), entity);
                }
            }
        }
        handles
    }

    pub(crate) fn find_local_node(&self, world: &World, origin: Entity, authored_id: &str) -> Option<Entity> {
        if let Some((view, item)) = self.projected_item(origin) {
            let item = &self.collections.projection(view)?.mounted[item].1;
            return item.nodes.iter().copied().find(|&node| {
                world.get::<UIElement>(node).is_some_and(|el| {
                    el.local_id.as_deref() == Some(authored_id) || el.id.as_deref() == Some(authored_id)
                })
            });
        }
        self.find_authored_node(world, authored_id)
    }

    /// Number of live UI entities mounted in this canvas.
    pub fn node_count(&self, world: &World) -> usize {
        collect_pre_order(world, self.root).len()
    }

    /// What `control` holds beside its value, when anything has edited it.
    pub fn text_field<'w>(&self, world: &'w World, control: Entity) -> Option<acacia_ecs::Borrow<'w, TextFieldState>> {
        let guard = world.get::<UIControlState>(control)?;
        acacia_ecs::Borrow::try_map(guard, |c| c.text_field.as_ref()).ok()
    }

    /// Selection and caret of the currently focused control.
    pub fn selection(&self, world: &World) -> TextSelection {
        self.focused_node
            .and_then(|node| self.text_field(world, node))
            .map_or_else(TextSelection::default, |field| field.selection())
    }

    /// Active IME composition of the currently focused control.
    pub fn composition<'w>(&self, world: &'w World) -> Option<acacia_ecs::Borrow<'w, TextComposition>> {
        let guard = self.text_field(world, self.focused_node?)?;
        acacia_ecs::Borrow::try_map(guard, |field| field.composition()).ok()
    }

    /// Resolved computed style of `entity`.
    pub fn style<'w>(&self, world: &'w World, entity: Entity) -> acacia_ecs::Borrow<'w, ComputedStyle> {
        let guard = world
            .get::<crate::components::UIComputedStyle>(entity)
            .expect("live UI entity carries UIComputedStyle");
        acacia_ecs::Borrow::map(guard, |s| &s.computed)
    }

    /// Resolved computed style if `entity` is live.
    pub fn try_style<'w>(&self, world: &'w World, entity: Entity) -> Option<acacia_ecs::Borrow<'w, ComputedStyle>> {
        let guard = world.get::<crate::components::UIComputedStyle>(entity)?;
        Some(acacia_ecs::Borrow::map(guard, |s| &s.computed))
    }

    /// Walk the mounted tree depth-first and return the first matching element.
    pub fn query_selector(&self, world: &World, selector: &str) -> Option<Entity> {
        let views = UIWorldViews::new(world);
        views.tree(self).query_selector(selector)
    }

    /// Shaped text cached on `entity`, if present.
    pub fn shaped_text<'w>(&self, world: &'w World, entity: Entity) -> Option<acacia_ecs::Borrow<'w, ShapedText>> {
        let guard = world.get::<crate::components::UITextState>(entity)?;
        acacia_ecs::Borrow::try_map(guard, |t| t.shaped.as_ref()).ok()
    }

    /// Shape cache key cached on `entity`, if present.
    pub fn shaped_text_key<'w>(
        &self,
        world: &'w World,
        entity: Entity,
    ) -> Option<acacia_ecs::Borrow<'w, TextMeasureKey>> {
        let guard = world.get::<crate::components::UITextState>(entity)?;
        acacia_ecs::Borrow::try_map(guard, |t| t.measure_key.as_ref()).ok()
    }

    /// Atlas placement cache key cached on `entity`, if present.
    pub fn shaped_text_atlas_key<'w>(
        &self,
        world: &'w World,
        entity: Entity,
    ) -> Option<acacia_ecs::Borrow<'w, TextMeasureKey>> {
        let guard = world.get::<crate::components::UITextState>(entity)?;
        acacia_ecs::Borrow::try_map(guard, |t| t.atlas_key.as_ref()).ok()
    }

    /// The device pixels per layout pixel of the window this canvas draws on.
    pub fn device_ratio(&self) -> f32 {
        self.device_ratio
    }

    /// Font metrics source bound to this mounted document.
    pub fn font_metrics(&self) -> &acacia_text::FontMetricsSource {
        &self.font_metrics
    }

    /// Disjoint paint borrow over this mounted document: read-only ECS view,
    /// layout, inline layout, generated boxes, and mutable geometry cache.
    pub fn paint_parts<'a, 'w>(
        &'a mut self,
        views: &'a UIWorldViews<'w>,
    ) -> (
        crate::ecs_dom::UITreeView<'a, 'w>,
        &'a LayoutTree,
        &'a InlineLayoutState,
        &'a generated::GeneratedBoxes,
        &'a mut GeometryCache,
    ) {
        let view = views.tree_parts(
            self.root,
            &self.visual_order,
            &self.popups,
            &self.font_metrics,
            self.device_ratio,
        );
        (
            view,
            &self.layout_tree,
            &self.inline_layout,
            &self.generated,
            &mut self.geometry_cache,
        )
    }

    /// Measured border-box size before transforms, without traversing ancestors.
    pub fn layout_size(&self, world: &World, node: Entity) -> Option<[f32; 2]> {
        let layout = self.inline_layout.node_box(node).or_else(|| {
            world
                .get::<UILayoutState>(node)
                .and_then(|l| l.taffy_node)
                .map(|id| self.layout_tree.layout(id))
        })?;
        Some([layout.width, layout.height])
    }

    pub fn layout_rect(&self, world: &World, node: Entity) -> Option<Rect> {
        let views = UIWorldViews::new(world);
        crate::systems::coordinates::absolute_layout_rect(
            views.tree(self),
            &self.layout_tree,
            &self.inline_layout,
            node,
        )
    }

    /// What this mount means, as of the last refresh.
    pub fn semantics(&self) -> &UISemanticTree {
        &self.semantics
    }

    /// Derive the semantic tree again when a node says it is stale, and report
    /// whether it was derived.
    pub fn refresh_semantics(&mut self, world: &mut World) -> bool {
        if !self.any_dirty(world, DirtyFlags::SEMANTICS_DIRTY) {
            return false;
        }
        self.semantics = self.derive_semantics(world);
        self.presentation_revision += 1;
        for entity in collect_pre_order(world, self.root) {
            if let Some(mut layout) = world.get_component_mut::<UILayoutState>(entity) {
                layout.dirty.remove(DirtyFlags::SEMANTICS_DIRTY);
            }
        }
        true
    }
}

/// What one mounted canvas settled on at the end of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UISettledMark {
    pub(crate) canvas: Entity,
    pub(crate) instance: UIDocumentInstanceId,
    pub(crate) generation: u32,
    pub(crate) box_moves: u64,
    pub(crate) focused: Option<Entity>,
    pub(crate) mount: Option<crate::UICanvasMount>,
    pub(crate) window: acacia_window::WindowId,
    pub(crate) frame: Option<([f32; 4], (f32, f32))>,
}

/// The mounted documents of every canvas in a world.
pub struct UIDocumentStore {
    canvases: BTreeMap<Entity, Box<MountedUIInstance>>,
    pub(crate) dispatch_queue: Arc<crate::action_events::dispatch::DispatchQueue>,
    pub(crate) accessibility_ids: crate::systems::accessibility::AccessibilityNodeIds,
    pub(crate) settled_marks: Vec<UISettledMark>,
}

impl Resource for UIDocumentStore {}

impl UIDocumentStore {
    pub fn new() -> Self {
        Self {
            canvases: BTreeMap::new(),
            dispatch_queue: Default::default(),
            accessibility_ids: crate::systems::accessibility::AccessibilityNodeIds::new(),
            settled_marks: Vec::new(),
        }
    }

    pub fn get(&self, entity: Entity) -> Option<&MountedUIInstance> {
        self.canvases.get(&entity).map(Box::as_ref)
    }

    pub fn get_mut(&mut self, entity: Entity) -> Option<&mut MountedUIInstance> {
        self.canvases.get_mut(&entity).map(Box::as_mut)
    }

    pub fn canvas_entities(&self) -> Vec<Entity> {
        self.canvases.keys().copied().collect()
    }

    /// Insert a mounted instance directly into the store. Callers replacing an
    /// existing instance should prefer [`Self::mount`] so previous ECS element
    /// entities are despawned cleanly.
    pub fn insert(&mut self, entity: Entity, mut state: MountedUIInstance) -> Option<MountedUIInstance> {
        state.dispatch_queue = Arc::clone(&self.dispatch_queue);
        if self.canvases.get(&entity).is_some_and(|old| old.root() != state.root()) {
            self.accessibility_ids.retire_canvas(entity);
        }
        self.canvases.insert(entity, Box::new(state)).map(|boxed| *boxed)
    }

    /// Mount `state` onto `entity`, despawning any previous mounted document on
    /// `entity` first.
    pub fn mount(world: &mut World, entity: Entity, state: MountedUIInstance) {
        let previous = world
            .get_resource_mut::<Self>()
            .and_then(|mut store| store.remove(entity));
        if let Some(old) = previous {
            old.unmount(world);
        }
        if let Some(mut store) = world.get_resource_mut::<Self>() {
            store.insert(entity, state);
        }
    }

    /// Unmount `entity`, removing its instance from the store and despawning
    /// its ECS element and text entities.
    pub fn unmount(world: &mut World, entity: Entity) -> bool {
        let removed = world
            .get_resource_mut::<Self>()
            .and_then(|mut store| store.remove(entity));
        if let Some(instance) = removed {
            instance.unmount(world);
            if world.is_alive(entity) {
                world.remove_component::<crate::components::UICanvasBindings>(entity);
                world.remove_component::<crate::components::UICanvasCollections>(entity);
            }
            true
        } else {
            false
        }
    }

    pub fn remove(&mut self, entity: Entity) -> Option<MountedUIInstance> {
        self.accessibility_ids.retire_canvas(entity);
        self.canvases.remove(&entity).map(|boxed| *boxed)
    }

    /// Temporarily check out `canvas`'s mounted instance so a pass may mutate
    /// both `world` and the instance while keeping other canvases in the store.
    pub fn with_instance_mut<R>(
        world: &mut World,
        canvas: Entity,
        f: impl FnOnce(&mut World, &mut MountedUIInstance) -> R,
    ) -> Option<R> {
        let mut instance = world.get_resource_mut::<Self>()?.canvases.remove(&canvas)?;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(world, &mut instance)));
        if let Some(mut store) = world.get_resource_mut::<Self>() {
            store.canvases.insert(canvas, instance);
        }
        match result {
            Ok(value) => Some(value),
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }

    /// Run `f` for every mounted canvas in deterministic entity order, checking
    /// each instance out so `f` has simultaneous `&mut World` and
    /// `&mut MountedUIInstance`.
    pub fn for_each_instance_mut(world: &mut World, mut f: impl FnMut(&mut World, Entity, &mut MountedUIInstance)) {
        let canvases = world
            .get_resource::<Self>()
            .map(|store| store.canvas_entities())
            .unwrap_or_default();
        for canvas in canvases {
            Self::with_instance_mut(world, canvas, |world, instance| f(world, canvas, instance));
        }
    }

    /// Remove canvases failing `keep` and despawn their ECS element subtrees.
    pub fn retain_live(world: &mut World, mut keep: impl FnMut(Entity) -> bool) {
        let dropped: Vec<Entity> = world
            .get_resource::<Self>()
            .map(|store| store.canvases.keys().copied().filter(|&e| !keep(e)).collect())
            .unwrap_or_default();
        for canvas in dropped {
            Self::unmount(world, canvas);
        }
    }

    /// Remove a listener by its element and id from `world`'s
    /// [`acacia_events::EventListeners`].
    pub fn remove_event_listener(
        world: &mut World,
        element: Entity,
        listener: acacia_ui_api::UIListenerId,
    ) -> Result<bool, acacia_ui_api::UICommandError> {
        let entity = {
            let Some(store) = world.get_resource::<Self>() else {
                return Err(acacia_ui_api::UICommandError::UnknownElement);
            };
            let canvas = crate::presentation::element_owner(world, &store, element)?;
            let state = store.get(canvas).ok_or(acacia_ui_api::UICommandError::UnknownElement)?;
            state.resolve(world, element)?
        };
        Ok(crate::action_events::dispatch::remove_entity_listener(
            world, entity, listener,
        ))
    }

    /// Whether `listener` is installed on `element` of the instance mounted on
    /// `canvas`.
    pub fn owns_listener(
        world: &World,
        canvas: Entity,
        element: Entity,
        listener: acacia_ui_api::UIListenerId,
    ) -> bool {
        let Some(store) = world.get_resource::<Self>() else {
            return false;
        };
        let Some(state) = store.get(canvas) else {
            return false;
        };
        let Ok(entity) = state.resolve(world, element) else {
            return false;
        };
        crate::action_events::dispatch::has_entity_listener(world, entity, listener)
    }

    /// Remove every UI listener owned by `owner` (or only `instance`) across
    /// `world`'s [`acacia_events::EventListeners`].
    pub fn remove_listeners_of(world: &mut World, owner: acacia_ui_api::UIListenerHostKind, instance: Option<u64>) {
        crate::action_events::dispatch::remove_listeners_of(world, owner, instance);
    }

    pub fn contains(&self, entity: Entity) -> bool {
        self.canvases.contains_key(&entity)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Entity, &MountedUIInstance)> {
        self.canvases.iter().map(|(entity, boxed)| (entity, boxed.as_ref()))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Entity, &mut MountedUIInstance)> {
        self.canvases.iter_mut().map(|(entity, boxed)| (entity, boxed.as_mut()))
    }

    pub(crate) fn accessibility_parts_mut(
        &mut self,
    ) -> (
        &BTreeMap<Entity, Box<MountedUIInstance>>,
        &mut crate::systems::accessibility::AccessibilityNodeIds,
    ) {
        (&self.canvases, &mut self.accessibility_ids)
    }
}

impl Default for UIDocumentStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/mounted/mod.rs"]
mod tests;
