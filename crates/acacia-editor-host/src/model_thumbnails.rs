use crate::world_view::WorldView;
use acacia_core::AssetId;
use acacia_editor::session::EditorSession;
use acacia_node::NodeFile;
use std::collections::{HashSet, VecDeque};
use std::time::Instant;

pub const THUMBNAIL_RENDER_SIZE: u32 = 128;

/// Completed Game View frames to settle before capturing, so the model's GPU
/// mesh/material uploads are present in the captured frame regardless of any
/// one-frame upload latency.
const THUMBNAIL_SETTLE_FRAMES: u8 = 3;

pub use crate::model_assets::ThumbnailKey;
use crate::model_assets::{ImportedModelTarget, imported_model_targets};

/// The world a model thumbnail is drawn in: the model's `#node.acacia`
/// fragment at `instance_path`, lit, and framed by a camera once its world
/// bounds are known. The bounds-less world is the probe that measures them.
pub type ThumbnailWorld = fn(instance_path: &str, bounds: Option<([f32; 3], [f32; 3])>) -> NodeFile;

/// The thumbnail world of the package that draws models.
pub struct ModelThumbnailWorld {
    pub package: &'static str,
    pub world: ThumbnailWorld,
}

struct InFlight {
    target: ImportedModelTarget,
    completed: u8,
    last_frame: Option<Vec<u8>>,
}

/// Bookkeeping for the one-at-a-time thumbnail render pipeline.
struct ThumbnailQueue {
    pending: VecDeque<ImportedModelTarget>,
    /// Keys currently pending or in flight, so a model is not enqueued twice.
    queued: HashSet<ThumbnailKey>,
    /// Keys whose render failed; not retried until the action digest changes (the
    /// key leaves the live set), which prevents a per-tick retry-loop.
    failed: HashSet<ThumbnailKey>,
    in_flight: Option<InFlight>,
    dirty: bool,
}

impl ThumbnailQueue {
    fn new() -> Self {
        Self {
            pending: VecDeque::new(),
            queued: HashSet::new(),
            failed: HashSet::new(),
            in_flight: None,
            dirty: true,
        }
    }

    /// Enqueue every renderable target not already cached, queued, or failed, and
    /// forget queue/failure state for keys no longer present (deleted or
    /// reimported to a new action digest). Returns the still-live key set so the
    /// caller can evict stale cached renders. `is_cached` reports whether a
    /// finished render already exists for a key.
    fn enqueue_missing(
        &mut self,
        targets: &[ImportedModelTarget],
        is_cached: impl Fn(&ThumbnailKey) -> bool,
    ) -> HashSet<ThumbnailKey> {
        let live: HashSet<ThumbnailKey> = targets.iter().map(ImportedModelTarget::key).collect();
        self.failed.retain(|key| live.contains(key));
        self.queued.retain(|key| live.contains(key));
        self.pending.retain(|target| live.contains(&target.key()));
        if let Some(in_flight) = &self.in_flight
            && !live.contains(&in_flight.target.key())
        {
            // The in-flight model vanished or was reimported: abandon it so a
            // fresh capture (new key) can start.
            self.in_flight = None;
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
        self.dirty = true;
    }

    #[cfg(test)]
    fn pending_ids(&self) -> Vec<String> {
        self.pending.iter().map(|target| target.asset_id.clone()).collect()
    }
}

/// Advance the model-thumbnail pipeline by one step. Renders at most one model at
/// a time using the non-blocking `render_runtime`/`poll_pending_frame` idiom, so
/// a single call never blocks the UI thread. A no-op when the dedicated device is
/// unavailable (`gpu_ready() == false`), the editor links no World View or no
/// package draws models.
pub struct ModelThumbnails {
    renderer: Option<Box<dyn WorldView>>,
    world: Option<ThumbnailWorld>,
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
    pub fn new(renderer: Option<Box<dyn WorldView>>) -> Self {
        Self {
            renderer,
            world: acacia_editor_protocol::editor_registry()
                .entries::<ModelThumbnailWorld>()
                .iter()
                .min_by_key(|world| world.package)
                .map(|world| world.world),
            queue: ThumbnailQueue::new(),
            cached: HashSet::new(),
        }
    }

    /// Take over from a thumbnail renderer that drew nothing, clearing queue
    /// and cache state tied to the old renderer so pending models render anew.
    pub(crate) fn replace_renderer(&mut self, renderer: Box<dyn WorldView>) {
        self.renderer = Some(renderer);
        self.queue.invalidate_all();
        self.cached.clear();
    }

    #[cfg(test)]
    pub(crate) fn set_world(&mut self, world: ThumbnailWorld) {
        self.world = Some(world);
    }

    /// Finish a single model thumbnail synchronously so callers such as
    /// `Assets.GetPreview` receive pixels instead of a pending `null`. Returns
    /// `Ok(None)` when the asset is not a renderable model, has no renderable
    /// mesh geometry, or no 3D thumbnail renderer is linked.
    pub fn render_now(
        &mut self,
        session: &EditorSession,
        asset_id: &str,
    ) -> Result<Option<RenderedThumbnail>, crate::world_view::WorldViewError> {
        let Some(target) = imported_model_targets(session.assets())
            .into_iter()
            .find(|target| target.asset_id == asset_id)
        else {
            return Ok(None);
        };
        let (Some(renderer), Some(world)) = (self.renderer.as_deref_mut(), self.world) else {
            return Ok(None);
        };
        if !renderer.gpu_ready() {
            return Err(crate::world_view::WorldViewError::Unavailable);
        }
        let key = target.key();
        if let Some(in_flight) = self.queue.in_flight.take() {
            let in_flight_key = in_flight.target.key();
            if in_flight_key != key {
                self.queue.pending.push_front(in_flight.target);
                self.queue.queued.insert(in_flight_key);
            } else {
                self.queue.queued.remove(&in_flight_key);
            }
        }
        self.queue.pending.retain(|queued| queued.key() != key);
        self.queue.queued.remove(&key);

        let probe = world(&target.instance_path, None);
        renderer.reload_runtime_world(&probe)?;
        let Some(bounds) = renderer.loaded_world_bounds() else {
            mark_failed(
                &mut self.queue.queued,
                &mut self.queue.failed,
                &target,
                "no renderable mesh geometry".to_string(),
            );
            return Ok(None);
        };

        let framed = world(&target.instance_path, Some(bounds));
        renderer.reload_runtime_world(&framed)?;
        let pixels = renderer.capture_frame(
            acacia_editor::viewport::ViewportSurfaceKind::RuntimeGameView,
            std::time::Duration::from_secs(10),
        )?;
        let (width, height) = (renderer.width(), renderer.height());
        let expected = usize::try_from(u64::from(width) * u64::from(height) * 4).ok();
        if width == 0 || height == 0 || expected != Some(pixels.len()) {
            return Err(crate::world_view::WorldViewError::renderer(std::io::Error::other(
                format!(
                    "model thumbnail capture returned {} bytes for {}x{}",
                    pixels.len(),
                    width,
                    height
                ),
            )));
        }
        self.queue.failed.remove(&key);
        self.cached.insert(key.clone());
        Ok(Some(RenderedThumbnail {
            asset_id: key.0,
            import_action_sha256: key.1,
            width,
            height,
            pixels,
        }))
    }

    pub fn refresh_imported_assets(
        &mut self,
        changed: &[AssetId],
        removed: &[AssetId],
    ) -> Result<(), crate::world_view::WorldViewError> {
        let result = self.renderer.as_mut().map_or(Ok(()), |renderer| {
            renderer.refresh_imported_assets(changed, removed).map(|_| ())
        });
        self.queue.invalidate_all();
        self.cached.clear();
        result
    }

    /// The loads of imported outputs the thumbnail view failed to decode
    /// since the last call, for the editor to import them again from source.
    pub fn take_failed_loads(&mut self) -> Vec<acacia_asset::FailedLoad> {
        self.renderer
            .as_mut()
            .map_or_else(Vec::new, |renderer| renderer.take_failed_loads())
    }

    /// Draw the models of `keys` again, whose renders the thumbnail cache let
    /// go of.
    pub(crate) fn draw_again(&mut self, keys: &HashSet<ThumbnailKey>) {
        self.cached.retain(|key| !keys.contains(key));
        self.queue.dirty = true;
    }

    pub(crate) fn mark_dirty(&mut self) {
        self.queue.dirty = true;
    }

    /// When the next poll has work: at once while a capture is under way, a
    /// model waits for one, or the asset set changed since the last rescan.
    /// `None` while settled or while nothing here can draw one.
    pub(crate) fn due(&self, now: Instant) -> Option<Instant> {
        let renderer = self.renderer.as_deref()?;
        self.world?;
        if !renderer.gpu_ready() {
            return None;
        }
        (self.queue.in_flight.is_some() || !self.queue.pending.is_empty() || self.queue.dirty).then_some(now)
    }

    pub fn poll(&mut self, session: &EditorSession) -> ThumbnailUpdate {
        let Self {
            renderer,
            world,
            queue,
            cached,
        } = self;
        let mut update = ThumbnailUpdate::default();
        let (Some(renderer), Some(world)) = (renderer.as_deref_mut(), *world) else {
            return update;
        };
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
                            cached.insert((frame.asset_id.clone(), frame.import_action_sha256.clone()));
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

        // Idle: refill the queue when the asset set or renderer changed.
        if queue.pending.is_empty() && queue.dirty {
            queue.dirty = false;
            let targets = imported_model_targets(session.assets());
            let live = queue.enqueue_missing(&targets, |key| cached.contains(key));
            cached.retain(|key| live.contains(key));
            update.live_keys = Some(live);
        }

        let Some(target) = queue.pending.pop_front() else {
            return update;
        };
        start_capture(
            renderer,
            world,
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
    renderer: &mut dyn WorldView,
    world: ThumbnailWorld,
    queued: &mut HashSet<ThumbnailKey>,
    failed: &mut HashSet<ThumbnailKey>,
    in_flight: &mut Option<InFlight>,
    target: ImportedModelTarget,
) {
    // Probe pass: load the bare model to measure its world-space bounds.
    let probe = world(&target.instance_path, None);
    if let Err(err) = renderer.reload_runtime_world(&probe) {
        mark_failed(queued, failed, &target, err.to_string());
        return;
    }
    let Some(bounds) = renderer.loaded_world_bounds() else {
        // No hydrated mesh: the model would render blank, so skip it.
        mark_failed(queued, failed, &target, "no renderable mesh geometry".to_string());
        return;
    };

    // Frame pass: reload with the measured Camera3D and a key light.
    let framed = world(&target.instance_path, Some(bounds));
    if let Err(err) = renderer.reload_runtime_world(&framed) {
        mark_failed(queued, failed, &target, err.to_string());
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
    target: &ImportedModelTarget,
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

fn finish_capture(queue: &mut ThumbnailQueue, in_flight: InFlight, size: [u32; 2]) -> Option<RenderedThumbnail> {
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
