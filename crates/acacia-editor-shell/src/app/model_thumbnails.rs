//! Rendered 3D asset-browser thumbnails for imported models (C5).
//!
//! A dedicated fourth [`ViewportRenderer`] (its own 128x128 wgpu device) renders
//! each imported model into a small image that replaces the flat Mesh/Model
//! placeholder in the asset grid. The pipeline is driven off the viewport timer,
//! one model at a time:
//!
//! 1. `renderable_thumbnail_targets` selects the top-level Mesh/Model rows the
//!    user sees that carry a `<source>#node.acacia` sibling (real materials). A
//!    bare mesh without the sibling would render blank (a NIL-material mesh is
//!    skipped by the draw pass), so it keeps its placeholder.
//! 2. [`ThumbnailQueue`] tracks pending/queued/failed keys and the single
//!    in-flight capture, never re-enqueuing a failed key until its import
//!    fingerprint changes (no retry-loop).
//! 3. [`drive_thumbnail_surface`] probes the model's world-space bounds, frames a
//!    `Camera3D` at the editor's 3/4 angle, renders a few Game View frames to let
//!    the GPU uploads settle, then caches the RGBA readback as a slint `Image`
//!    and refreshes the asset browser via an `Assets` hint.
//!
//! Failure policy: log once, mark failed, keep the placeholder. If the fourth
//! device cannot be created (`gpu_ready() == false`, e.g. the render package is
//! off) the whole driver is a no-op and every Mesh/Model row keeps its
//! placeholder.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorRefreshHint;
use acacia_editor::state::AssetEntry;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use crate::viewport_contract::ViewportRenderer;
use crate::MainWindow;

use super::surface_sync::sync_hints_surfaces;
use super::viewport_preview::thumbnail_preview_world;
use super::THUMBS;

/// The dedicated thumbnail renderer's square edge, in pixels (its own device).
pub(super) const THUMBNAIL_RENDER_SIZE: u32 = 128;

/// Completed Game View frames to settle before capturing, so the model's GPU
/// mesh/material uploads are present in the captured frame regardless of any
/// one-frame upload latency.
const THUMBNAIL_SETTLE_FRAMES: u8 = 3;

/// Minimum wait between idle rescans of the asset set for newly renderable
/// models, so an otherwise-idle editor does not snapshot the service every tick.
const THUMBNAIL_RESCAN_INTERVAL: Duration = Duration::from_millis(400);

type ThumbnailKey = (String, String);

/// A model whose top-level browser row can be rendered into a thumbnail. The
/// cache key is the row the user sees (`asset_id`, `import_fingerprint`); the
/// instance path is its `#node.acacia` fragment, whose real materials render
/// non-blank.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ThumbnailTarget {
    pub(super) asset_id: String,
    pub(super) import_fingerprint: String,
    pub(super) instance_path: String,
}

impl ThumbnailTarget {
    fn key(&self) -> ThumbnailKey {
        (self.asset_id.clone(), self.import_fingerprint.clone())
    }
}

/// Every renderable-model target visible in the browser grid: a top-level (no
/// `#`) Mesh/Model entry that carries a `<path>#node.acacia` sibling. Mirrors the
/// drag-to-instantiate classifier's sibling rule (`classify_world_asset_drop`),
/// so a thumbnail shows exactly what a drop would place.
pub(super) fn renderable_thumbnail_targets(assets: &[AssetEntry]) -> Vec<ThumbnailTarget> {
    assets
        .iter()
        .filter(|asset| !asset.path.contains('#'))
        .filter(|asset| matches!(asset.kind.as_str(), "Mesh" | "Model"))
        .filter_map(|asset| {
            let sibling = format!("{}#node.acacia", asset.path);
            assets
                .iter()
                .any(|other| other.path == sibling)
                .then(|| ThumbnailTarget {
                    asset_id: asset.id.clone(),
                    import_fingerprint: asset.import_fingerprint.clone(),
                    instance_path: sibling,
                })
        })
        .collect()
}

struct InFlight {
    target: ThumbnailTarget,
    completed: u8,
    last_frame: Option<Vec<u8>>,
}

/// Bookkeeping for the one-at-a-time thumbnail render pipeline.
pub(super) struct ThumbnailQueue {
    pending: VecDeque<ThumbnailTarget>,
    /// Keys currently pending or in flight, so a model is not enqueued twice.
    queued: HashSet<ThumbnailKey>,
    /// Keys whose render failed; not retried until the fingerprint changes (the
    /// key leaves the live set), which prevents a per-tick retry-loop.
    failed: HashSet<ThumbnailKey>,
    in_flight: Option<InFlight>,
    last_rescan: Option<Instant>,
}

impl ThumbnailQueue {
    pub(super) fn new() -> Self {
        Self {
            pending: VecDeque::new(),
            queued: HashSet::new(),
            failed: HashSet::new(),
            in_flight: None,
            last_rescan: None,
        }
    }

    /// Enqueue every renderable target not already cached, queued, or failed, and
    /// forget queue/failure state for keys no longer present (deleted or
    /// reimported to a new fingerprint). Returns the still-live key set so the
    /// caller can evict stale cached renders. `is_cached` reports whether a
    /// finished render already exists for a key.
    pub(super) fn enqueue_missing(
        &mut self,
        targets: &[ThumbnailTarget],
        is_cached: impl Fn(&ThumbnailKey) -> bool,
    ) -> HashSet<ThumbnailKey> {
        let live: HashSet<ThumbnailKey> = targets.iter().map(ThumbnailTarget::key).collect();
        self.failed.retain(|key| live.contains(key));
        self.queued.retain(|key| live.contains(key));
        self.pending.retain(|target| live.contains(&target.key()));
        if let Some(in_flight) = &self.in_flight {
            if !live.contains(&in_flight.target.key()) {
                // The in-flight model vanished or was reimported: abandon it so a
                // fresh capture (new key) can start.
                self.in_flight = None;
            }
        }
        for target in targets {
            let key = target.key();
            if is_cached(&key) || self.failed.contains(&key) || self.queued.contains(&key) {
                continue;
            }
            self.queued.insert(key);
            self.pending.push_back(target.clone());
        }
        live
    }

    /// Abandon every queued or in-flight render and force an immediate rescan.
    ///
    /// A model thumbnail depends on more than its top-level model asset id: an
    /// external texture or material can change while the model's own browser
    /// fingerprint stays stable. Imported-asset refresh therefore invalidates
    /// this whole small cache instead of trying to map dependency ids back to
    /// their owning model rows.
    pub(super) fn invalidate_all(&mut self) {
        self.pending.clear();
        self.queued.clear();
        self.failed.clear();
        self.in_flight = None;
        self.last_rescan = None;
    }

    #[cfg(test)]
    fn pending_ids(&self) -> Vec<String> {
        self.pending
            .iter()
            .map(|target| target.asset_id.clone())
            .collect()
    }
}

/// Advance the model-thumbnail pipeline by one step. Renders at most one model at
/// a time using the non-blocking `render_runtime`/`poll_pending_frame` idiom, so
/// a single call never blocks the UI thread. A no-op when the dedicated device is
/// unavailable (`gpu_ready() == false`).
pub(super) fn drive_thumbnail_surface(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    queue: &mut ThumbnailQueue,
) {
    let mut renderer = renderer.borrow_mut();
    if !renderer.gpu_ready() {
        // Graceful degradation: no fourth device, so keep the placeholders.
        return;
    }

    // Advance an in-flight capture before starting a new one.
    if queue.in_flight.is_some() {
        if renderer.has_pending_readback() {
            if let Some(bytes) = renderer.poll_pending_frame() {
                let (width, height) = (renderer.width(), renderer.height());
                let ready = {
                    let in_flight = queue.in_flight.as_mut().expect("in_flight present");
                    in_flight.completed = in_flight.completed.saturating_add(1);
                    in_flight.last_frame = Some(bytes);
                    in_flight.completed >= THUMBNAIL_SETTLE_FRAMES
                };
                if ready {
                    let in_flight = queue.in_flight.take().expect("in_flight present");
                    finish_capture(
                        &mut queue.queued,
                        &mut queue.failed,
                        in_flight,
                        width,
                        height,
                        window,
                        host,
                    );
                } else {
                    // Kick the next settle frame (readback is now clear).
                    renderer.render_runtime();
                }
            }
            // else: the GPU readback is not ready yet; retry next tick.
        } else {
            // Defensive: no readback pending but still settling -- re-kick.
            renderer.render_runtime();
        }
        return;
    }

    // Idle: refill the queue from the current asset set at a throttled cadence.
    if queue.pending.is_empty() {
        let now = Instant::now();
        let due = queue
            .last_rescan
            .map(|last| now.duration_since(last) >= THUMBNAIL_RESCAN_INTERVAL)
            .unwrap_or(true);
        if !due {
            return;
        }
        queue.last_rescan = Some(now);
        let snapshot = host.borrow().service().snapshot();
        let targets = renderable_thumbnail_targets(&snapshot.assets);
        THUMBS.with(|thumbs| {
            let live = queue.enqueue_missing(&targets, |key| thumbs.has_render(&key.0, &key.1));
            thumbs.retain_renders(&live);
        });
    }

    let Some(target) = queue.pending.pop_front() else {
        return;
    };
    start_capture(
        &mut renderer,
        &mut queue.queued,
        &mut queue.failed,
        &mut queue.in_flight,
        target,
    );
}

/// Load the model, measure its bounds, reload it under a framed camera + light,
/// and kick the first settle frame. On any load failure the target is marked
/// failed (kept out of the retry-loop) and no capture starts.
fn start_capture(
    renderer: &mut ViewportRenderer,
    queued: &mut HashSet<ThumbnailKey>,
    failed: &mut HashSet<ThumbnailKey>,
    in_flight: &mut Option<InFlight>,
    target: ThumbnailTarget,
) {
    // Probe pass: load the bare model to measure its world-space bounds.
    let probe = thumbnail_preview_world(&target.instance_path, None);
    if let Err(err) = renderer.reload_runtime_world(&probe) {
        mark_failed(queued, failed, &target, err);
        return;
    }
    let Some(bounds) = renderer.loaded_world_bounds() else {
        // No hydrated mesh: the model would render blank, so skip it.
        mark_failed(
            queued,
            failed,
            &target,
            "no renderable mesh geometry".to_string(),
        );
        return;
    };

    // Frame pass: reload with the measured Camera3D and a key light.
    let framed = thumbnail_preview_world(&target.instance_path, Some(bounds));
    if let Err(err) = renderer.reload_runtime_world(&framed) {
        mark_failed(queued, failed, &target, err);
        return;
    }
    renderer.render_runtime();
    *in_flight = Some(InFlight {
        target,
        completed: 0,
        last_frame: None,
    });
}

fn mark_failed(
    queued: &mut HashSet<ThumbnailKey>,
    failed: &mut HashSet<ThumbnailKey>,
    target: &ThumbnailTarget,
    reason: String,
) {
    let key = target.key();
    queued.remove(&key);
    failed.insert(key);
    tracing::warn!(
        target: "thumbnails",
        "skipping 3D thumbnail for {}: {reason}",
        target.asset_id
    );
}

fn finish_capture(
    queued: &mut HashSet<ThumbnailKey>,
    failed: &mut HashSet<ThumbnailKey>,
    in_flight: InFlight,
    width: u32,
    height: u32,
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
) {
    let key = in_flight.target.key();
    queued.remove(&key);
    let image = in_flight
        .last_frame
        .as_deref()
        .and_then(|bytes| rgba_to_image(bytes, width, height));
    match image {
        Some(image) => {
            THUMBS.with(|thumbs| thumbs.insert_render(&key.0, &key.1, image));
            refresh_asset_browser(window, host);
        }
        None => {
            failed.insert(key);
        }
    }
}

fn rgba_to_image(bytes: &[u8], width: u32, height: u32) -> Option<Image> {
    if width == 0 || height == 0 || bytes.len() != (width as usize) * (height as usize) * 4 {
        return None;
    }
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(bytes, width, height);
    Some(Image::from_rgba8(buffer))
}

/// Rebuild the asset browser rows so a freshly cached render replaces its
/// placeholder. The `Assets` hint re-reads `THUMBS` while building each row.
fn refresh_asset_browser(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let snapshot = host.borrow().service().snapshot();
    sync_hints_surfaces(window, &snapshot, &[EditorRefreshHint::Assets]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, fp: &str, path: &str) -> AssetEntry {
        AssetEntry::new(id, "hero", "Model", path).with_import_fingerprint(fp)
    }

    fn node(path: &str) -> AssetEntry {
        AssetEntry::new("node", "hero", "Node", path)
    }

    #[test]
    fn only_models_with_a_node_sibling_are_renderable() {
        let assets = vec![
            model("m1", "fp", "assets/hero.fbx"),
            node("assets/hero.fbx#node.acacia"),
            // Bare mesh with no sibling: not renderable (would draw blank).
            model("m2", "fp", "assets/bare.glb"),
            // A texture is never a thumbnail target.
            AssetEntry::new("t", "albedo", "Texture", "assets/albedo.png"),
        ];
        let targets = renderable_thumbnail_targets(&assets);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].asset_id, "m1");
        assert_eq!(targets[0].instance_path, "assets/hero.fbx#node.acacia");
    }

    #[test]
    fn stale_mesh_kind_dispatches_like_model() {
        // The unified importer reports "Model", but a stale build-layer entry may
        // still say "Mesh"; both are renderable when the sibling exists.
        let assets = vec![
            AssetEntry::new("m", "hero", "Mesh", "assets/hero.fbx"),
            node("assets/hero.fbx#node.acacia"),
        ];
        assert_eq!(renderable_thumbnail_targets(&assets).len(), 1);
    }

    #[test]
    fn enqueue_skips_cached_and_deduplicates() {
        let mut queue = ThumbnailQueue::new();
        let assets = vec![
            model("m1", "fp", "assets/a.fbx"),
            node("assets/a.fbx#node.acacia"),
            model("m2", "fp", "assets/b.fbx"),
            node("assets/b.fbx#node.acacia"),
        ];
        let targets = renderable_thumbnail_targets(&assets);

        // m1 already has a render; only m2 is enqueued.
        let cached: HashSet<ThumbnailKey> = [("m1".to_string(), "fp".to_string())].into();
        queue.enqueue_missing(&targets, |key| cached.contains(key));
        assert_eq!(queue.pending_ids(), vec!["m2".to_string()]);

        // A second pass does not double-enqueue m2 (already queued).
        queue.enqueue_missing(&targets, |key| cached.contains(key));
        assert_eq!(queue.pending_ids(), vec!["m2".to_string()]);
    }

    #[test]
    fn failed_keys_are_not_retried_until_the_fingerprint_changes() {
        let mut queue = ThumbnailQueue::new();
        let assets = vec![
            model("m1", "fp1", "assets/a.fbx"),
            node("assets/a.fbx#node.acacia"),
        ];
        let targets = renderable_thumbnail_targets(&assets);
        queue.enqueue_missing(&targets, |_| false);
        let target = queue.pending.pop_front().unwrap();
        mark_failed(&mut queue.queued, &mut queue.failed, &target, "boom".into());

        // Same fingerprint: the failed model is not re-enqueued (no retry-loop).
        queue.enqueue_missing(&targets, |_| false);
        assert!(queue.pending.is_empty());

        // A reimport (new fingerprint => new key) clears the failure and retries.
        let reimported = vec![
            model("m1", "fp2", "assets/a.fbx"),
            node("assets/a.fbx#node.acacia"),
        ];
        let reimported = renderable_thumbnail_targets(&reimported);
        queue.enqueue_missing(&reimported, |_| false);
        assert_eq!(queue.pending_ids(), vec!["m1".to_string()]);
    }

    #[test]
    fn invalidating_imported_content_drops_all_queue_state_and_rescans_immediately() {
        let mut queue = ThumbnailQueue::new();
        let assets = vec![
            model("m1", "fp1", "assets/a.fbx"),
            node("assets/a.fbx#node.acacia"),
            model("m2", "fp2", "assets/b.fbx"),
            node("assets/b.fbx#node.acacia"),
        ];
        let targets = renderable_thumbnail_targets(&assets);
        queue.enqueue_missing(&targets, |_| false);
        queue.failed.insert(("old".to_string(), "fp".to_string()));
        queue.last_rescan = Some(Instant::now());

        queue.invalidate_all();

        assert!(queue.pending.is_empty());
        assert!(queue.queued.is_empty());
        assert!(queue.failed.is_empty());
        assert!(queue.last_rescan.is_none());
    }

    #[test]
    fn enqueue_returns_the_live_key_set_for_eviction() {
        let mut queue = ThumbnailQueue::new();
        let assets = vec![
            model("m1", "fp", "assets/a.fbx"),
            node("assets/a.fbx#node.acacia"),
        ];
        let targets = renderable_thumbnail_targets(&assets);
        let live = queue.enqueue_missing(&targets, |_| false);
        assert!(live.contains(&("m1".to_string(), "fp".to_string())));
        assert_eq!(live.len(), 1);
    }
}

#[cfg(all(test, feature = "editor-package-acacia-render"))]
mod gpu_tests {
    use super::super::viewport_preview::{
        thumbnail_camera_node, thumbnail_light_node, thumbnail_preview_world,
    };
    use super::super::viewport_startup::summarize;
    use super::*;
    use acacia_asset::{profile_cache_path, project_import_cache_dir};
    use acacia_core::AssetId;
    use acacia_mesh::{cube_mesh, encode_mesh};
    use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings, Transform3DData};
    use std::time::Duration;
    use uuid::Uuid;

    /// A scaffold-style untextured unlit material (renders non-blank regardless
    /// of lighting), mirroring the shape `default.acaciadata` carries.
    const DEFAULT_UNLIT_ACACIADATA: &str = "type = \"acacia.material.unlit\"\n\n\
         base_color = [1.0, 1.0, 1.0, 1.0]\n\
         alpha_mode = \"opaque\"\n";

    fn mesh_node(root_id: Uuid, mesh_id: AssetId, material_id: AssetId) -> NodeData {
        let mut mesh_fields = toml::Table::new();
        mesh_fields.insert("Mesh".to_string(), toml::Value::String(mesh_id.to_string()));
        let mut renderer_fields = toml::Table::new();
        renderer_fields.insert(
            "Material".to_string(),
            toml::Value::String(material_id.to_string()),
        );
        let mut components = toml::Table::new();
        components.insert("MeshFilter3D".to_string(), toml::Value::Table(mesh_fields));
        components.insert(
            "MeshRenderer3D".to_string(),
            toml::Value::Table(renderer_fields),
        );
        NodeData {
            id: Uuid::new_v4(),
            name: "Model".to_string(),
            order: 1,
            parent: Some(root_id),
            dimension: Some("3d".to_string()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components,
            scripts: toml::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }
    }

    /// End-to-end GPU coverage: the framed thumbnail world (a real mesh + unlit
    /// material under `thumbnail_camera_node`/`thumbnail_light_node`) rendered
    /// through `render_runtime` must produce a non-blank frame. Exercises the
    /// real Metal readback path here. Skips cleanly if no GPU device is available.
    #[test]
    fn framed_model_thumbnail_renders_non_blank() {
        let mut renderer = ViewportRenderer::new(THUMBNAIL_RENDER_SIZE, THUMBNAIL_RENDER_SIZE);
        if !renderer.gpu_ready() {
            return;
        }

        let dir = tempfile::tempdir().unwrap();
        let mesh_id = AssetId::new();
        let material_id = AssetId::new();
        let mesh = cube_mesh();
        std::fs::write(
            dir.path().join(format!("{mesh_id}.bin")),
            encode_mesh(&mesh),
        )
        .unwrap();
        std::fs::write(
            dir.path().join(format!("{material_id}.bin")),
            DEFAULT_UNLIT_ACACIADATA,
        )
        .unwrap();

        let root_asset = AssetId::new();
        let root_id = root_asset.uuid();
        let world = NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "Thumbnail".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![
                NodeData {
                    id: root_id,
                    name: "Root".to_string(),
                    order: 0,
                    parent: None,
                    dimension: Some("3d".to_string()),
                    transform_3d: Some(Transform3DData::default()),
                    transform_2d: None,
                    components: toml::Table::new(),
                    scripts: toml::Table::new(),
                    refs: Default::default(),
                    instance: None,
                    overrides: None,
                },
                mesh_node(root_id, mesh_id, material_id),
                thumbnail_light_node(root_asset),
                thumbnail_camera_node(root_asset, mesh.bounds.min, mesh.bounds.max),
            ],
        };

        renderer.set_mesh_cache_dir(dir.path().to_path_buf());
        renderer.reload_runtime_world(&world).unwrap();

        // Mirror the production capture point exactly: render `THUMBNAIL_SETTLE_FRAMES`
        // Game View frames and capture the last one, proving the settle count is
        // enough for the model's GPU uploads to land before the thumbnail is read.
        let mut frame = Vec::new();
        for _ in 0..THUMBNAIL_SETTLE_FRAMES {
            renderer.render_runtime();
            frame = renderer
                .wait_for_pending_readback(Duration::from_secs(5))
                .expect("headless readback should complete within the timeout");
        }

        let (non_blank, mean) = summarize(&frame);
        assert!(
            non_blank,
            "a framed model thumbnail should render visible geometry (mean luma {mean})"
        );
    }

    /// The importer-emitted sub-asset node file a `#node.acacia` fragment
    /// resolves to: a single root carrying the model's real mesh + material.
    fn imported_mesh_subasset(mesh_id: AssetId, material_id: AssetId) -> NodeFile {
        let mut mesh_fields = toml::Table::new();
        mesh_fields.insert("Mesh".to_string(), toml::Value::String(mesh_id.to_string()));
        let mut renderer_fields = toml::Table::new();
        renderer_fields.insert(
            "Material".to_string(),
            toml::Value::String(material_id.to_string()),
        );
        let mut components = toml::Table::new();
        components.insert("MeshFilter3D".to_string(), toml::Value::Table(mesh_fields));
        components.insert(
            "MeshRenderer3D".to_string(),
            toml::Value::Table(renderer_fields),
        );
        NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "hero".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::new_v4(),
                name: "hero".to_string(),
                order: 0,
                parent: None,
                dimension: Some("3d".to_string()),
                transform_3d: Some(Transform3DData::default()),
                transform_2d: None,
                components,
                scripts: toml::Table::new(),
                refs: Default::default(),
                instance: None,
                overrides: None,
            }],
        }
    }

    /// End-to-end GPU coverage of the production thumbnail path for an *imported*
    /// model: the framed preview world is built by `thumbnail_preview_world` with
    /// the model's `#node.acacia` fragment path, whose bytes live only in the
    /// import cache. Loading it through `reload_runtime_world` must expand the
    /// fragment instance (the fix under test) so the real mesh renders non-blank.
    /// Skips cleanly if no GPU device is available.
    #[test]
    fn framed_fragment_instance_thumbnail_renders_non_blank() {
        let mut renderer = ViewportRenderer::new(THUMBNAIL_RENDER_SIZE, THUMBNAIL_RENDER_SIZE);
        if !renderer.gpu_ready() {
            return;
        }

        let project = tempfile::tempdir().unwrap();
        // The per-profile import cache doubles as the renderer's mesh cache dir.
        let cache_dir = project_import_cache_dir(project.path()).join("desktop");
        std::fs::create_dir_all(&cache_dir).unwrap();

        let mesh_id = AssetId::new();
        let material_id = AssetId::new();
        let mesh = cube_mesh();
        std::fs::write(cache_dir.join(format!("{mesh_id}.bin")), encode_mesh(&mesh)).unwrap();
        std::fs::write(
            cache_dir.join(format!("{material_id}.bin")),
            DEFAULT_UNLIT_ACACIADATA,
        )
        .unwrap();

        // Plant the imported sub-asset node file at its import-cache path and
        // register its fragment path, exactly as the model import pipeline would.
        let subasset_id = AssetId::new();
        std::fs::write(
            profile_cache_path(
                &project_import_cache_dir(project.path()),
                "desktop",
                subasset_id,
            ),
            toml::to_string_pretty(&imported_mesh_subasset(mesh_id, material_id)).unwrap(),
        )
        .unwrap();
        let fragment = "assets/hero.glb#node.acacia";
        std::fs::write(
            project.path().join("assets.registry"),
            format!(
                "[[assets]]\nid = \"{subasset_id}\"\npath = \"{fragment}\"\ntype_name = \"Node\"\n"
            ),
        )
        .unwrap();

        renderer.set_project_root(project.path().to_path_buf());
        renderer.set_mesh_cache_dir(cache_dir);

        let bounds = (mesh.bounds.min, mesh.bounds.max);
        let framed = thumbnail_preview_world(fragment, Some(bounds));
        renderer
            .reload_runtime_world(&framed)
            .expect("the imported-model fragment instance must expand and load");

        let mut frame = Vec::new();
        for _ in 0..THUMBNAIL_SETTLE_FRAMES {
            renderer.render_runtime();
            frame = renderer
                .wait_for_pending_readback(Duration::from_secs(5))
                .expect("headless readback should complete within the timeout");
        }

        let (non_blank, mean) = summarize(&frame);
        assert!(
            non_blank,
            "a fragment-instanced model thumbnail should render visible geometry (mean luma {mean})"
        );
    }
}
