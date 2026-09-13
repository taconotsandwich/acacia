use crate::viewport_contract::ViewportRenderer;
use crate::viewport_preview::thumbnail_preview_world;
use acacia_core::AssetId;
use acacia_editor::session::EditorSession;
use acacia_editor::state::AssetEntry;
use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

pub const THUMBNAIL_RENDER_SIZE: u32 = 128;

/// Completed Game View frames to settle before capturing, so the model's GPU
/// mesh/material uploads are present in the captured frame regardless of any
/// one-frame upload latency.
const THUMBNAIL_SETTLE_FRAMES: u8 = 3;

/// Minimum wait between idle rescans of the asset set for newly renderable
/// models, so an otherwise-idle editor does not snapshot the session every tick.
const THUMBNAIL_RESCAN_INTERVAL: Duration = Duration::from_millis(400);

pub type ThumbnailKey = (String, String);

/// A model whose top-level browser row can be rendered into a thumbnail. The
/// cache key is the row the user sees (`asset_id`, `import_action_sha256`); the
/// instance path is its `#node.acacia` fragment, whose real materials render
/// non-blank.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ThumbnailTarget {
    pub asset_id: String,
    pub import_action_sha256: String,
    pub instance_path: String,
}

impl ThumbnailTarget {
    fn key(&self) -> ThumbnailKey {
        (self.asset_id.clone(), self.import_action_sha256.clone())
    }
}

/// Every renderable-model target visible in the browser grid: a top-level (no
/// `#`) Mesh/Model entry that carries a `<path>#node.acacia` sibling. Mirrors the
/// drag-to-instantiate classifier's sibling rule (`classify_world_asset_drop`),
/// so a thumbnail shows exactly what a drop would place.
fn renderable_thumbnail_targets(assets: &[AssetEntry]) -> Vec<ThumbnailTarget> {
    assets
        .iter()
        .filter(|asset| !asset.path.contains('#'))
        .filter(|asset| {
            matches!(
                asset.kind.as_str(),
                "acacia.mesh.mesh" | "acacia.asset.model"
            )
        })
        .filter_map(|asset| {
            let sibling = format!("{}#node.acacia", asset.path);
            assets
                .iter()
                .any(|other| other.path == sibling)
                .then(|| ThumbnailTarget {
                    asset_id: asset.id.clone(),
                    import_action_sha256: asset.import_action_sha256.clone(),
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
struct ThumbnailQueue {
    pending: VecDeque<ThumbnailTarget>,
    /// Keys currently pending or in flight, so a model is not enqueued twice.
    queued: HashSet<ThumbnailKey>,
    /// Keys whose render failed; not retried until the action digest changes (the
    /// key leaves the live set), which prevents a per-tick retry-loop.
    failed: HashSet<ThumbnailKey>,
    in_flight: Option<InFlight>,
    last_rescan: Option<Instant>,
}

impl ThumbnailQueue {
    fn new() -> Self {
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
    /// reimported to a new action digest). Returns the still-live key set so the
    /// caller can evict stale cached renders. `is_cached` reports whether a
    /// finished render already exists for a key.
    fn enqueue_missing(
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
    /// action digest stays stable. Imported-asset refresh therefore invalidates
    /// this whole small cache instead of trying to map dependency ids back to
    /// their owning model rows.
    fn invalidate_all(&mut self) {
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
pub struct ModelThumbnails {
    renderer: ViewportRenderer,
    queue: ThumbnailQueue,
    cached: HashSet<ThumbnailKey>,
}

#[derive(Default)]
pub struct ThumbnailUpdate {
    pub completed: Option<RenderedThumbnail>,
    pub live_keys: Option<HashSet<ThumbnailKey>>,
}

pub struct RenderedThumbnail {
    pub asset_id: String,
    pub import_action_sha256: String,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl ModelThumbnails {
    pub fn new(renderer: ViewportRenderer) -> Self {
        Self {
            renderer,
            queue: ThumbnailQueue::new(),
            cached: HashSet::new(),
        }
    }

    pub fn refresh_imported_assets(
        &mut self,
        changed: &[AssetId],
        removed: &[AssetId],
    ) -> Result<(), String> {
        let result = self
            .renderer
            .refresh_imported_assets(changed, removed)
            .map(|_| ());
        self.queue.invalidate_all();
        self.cached.clear();
        result
    }

    pub fn poll(&mut self, session: &EditorSession) -> ThumbnailUpdate {
        let Self {
            renderer,
            queue,
            cached,
        } = self;
        let mut update = ThumbnailUpdate::default();
        if !renderer.gpu_ready() {
            // Graceful degradation: no fourth device, so keep the placeholders.
            return update;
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
                        update.completed = finish_capture(queue, in_flight, [width, height]);
                        if let Some(frame) = &update.completed {
                            cached.insert((
                                frame.asset_id.clone(),
                                frame.import_action_sha256.clone(),
                            ));
                        }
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
            return update;
        }

        // Idle: refill the queue from the current asset set at a throttled cadence.
        if queue.pending.is_empty() {
            let now = Instant::now();
            let due = queue
                .last_rescan
                .map(|last| now.duration_since(last) >= THUMBNAIL_RESCAN_INTERVAL)
                .unwrap_or(true);
            if !due {
                return update;
            }
            queue.last_rescan = Some(now);
            let snapshot = session.snapshot();
            let targets = renderable_thumbnail_targets(&snapshot.assets);
            let live = queue.enqueue_missing(&targets, |key| cached.contains(key));
            cached.retain(|key| live.contains(key));
            update.live_keys = Some(live);
        }

        let Some(target) = queue.pending.pop_front() else {
            return update;
        };
        start_capture(
            renderer,
            &mut queue.queued,
            &mut queue.failed,
            &mut queue.in_flight,
            target,
        );
        update
    }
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
    queue: &mut ThumbnailQueue,
    in_flight: InFlight,
    size: [u32; 2],
) -> Option<RenderedThumbnail> {
    let key = in_flight.target.key();
    queue.queued.remove(&key);
    if let Some(pixels) = in_flight.last_frame {
        let [width, height] = size;
        if width > 0 && height > 0 && pixels.len() == width as usize * height as usize * 4 {
            return Some(RenderedThumbnail {
                asset_id: key.0,
                import_action_sha256: key.1,
                width,
                height,
                pixels,
            });
        }
    }
    queue.failed.insert(key);
    None
}

#[cfg(test)]
#[path = "tests/model_thumbnails.rs"]
mod tests;
