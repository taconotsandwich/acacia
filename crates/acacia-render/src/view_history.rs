//! What a camera view carries from one frame it renders to the next, for
//! passes that build on earlier frames: how many frames in a row it has
//! rendered, its previous view-projection and jitter, the textures its
//! graph kept, and the state its features hold for it.

use std::any::Any;
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use acacia_core::{AssetId, Entity};
use acacia_ecs::{Resource, World};
use acacia_gpu::{TextureHandle, TexturePool};
use glam::{Mat4, Vec2};

use crate::camera::CurrentRenderView;
use crate::camera_source::CameraSourceKind;
use crate::frame_target::FrameTargetKind;
use crate::jitter::{jitter_clip, jitter_phase_count, jitter_pixels};

/// The target a view renders into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewTarget {
    /// The frame target of this kind.
    Frame(FrameTargetKind),
    /// The render texture whose handle has these bits.
    Texture(u64),
}

/// One view across frames: a camera and the target it renders into. An
/// output with no camera is the view of its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ViewKey {
    pub camera: Option<Entity>,
    pub kind: Option<CameraSourceKind>,
    pub target: ViewTarget,
}

/// What a view's history holds for. A frame that renders the view with
/// another shape starts its history over.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewShape {
    /// The size the view renders at, after render scale.
    pub render_size: (u32, u32),
    /// The size of the view on its target.
    pub output_size: (u32, u32),
    /// The renderer the view's camera names.
    pub renderer: Option<AssetId>,
}

/// What the features of a view hold for it for as long as it renders, through
/// changes of shape: one value of each type, made the first time a feature
/// asks for it and dropped when the view is forgotten. Clones share the
/// values.
#[derive(Clone, Default)]
pub struct ViewState(Arc<Mutex<Vec<Arc<dyn Any + Send + Sync>>>>);

impl ViewState {
    /// The view's value of type `T`, made with `T::default()` the first time.
    pub fn get_or_default<T: Any + Send + Sync + Default>(&self) -> Arc<T> {
        let mut values = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(value) = find(&values) {
            return value;
        }
        let value = Arc::new(T::default());
        values.push(value.clone());
        value
    }

    /// The view's value of type `T`, if a feature made one.
    pub fn get<T: Any + Send + Sync>(&self) -> Option<Arc<T>> {
        find(&self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

fn find<T: Any + Send + Sync>(values: &[Arc<dyn Any + Send + Sync>]) -> Option<Arc<T>> {
    values
        .iter()
        .find_map(|value| Arc::clone(value).downcast::<T>().ok())
}

impl PartialEq for ViewState {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for ViewState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let values = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        f.debug_struct("ViewState")
            .field("values", &values.len())
            .finish()
    }
}

/// The history of the view an output renders, while its graph is built and
/// run.
#[derive(Debug, Clone, PartialEq)]
pub struct CurrentViewHistory {
    key: ViewKey,
    frame_index: u64,
    previous_view_projection: Option<Mat4>,
    textures: Vec<(String, TextureHandle)>,
    state: ViewState,
}

impl Resource for CurrentViewHistory {}

impl CurrentViewHistory {
    /// The view being rendered.
    pub fn key(&self) -> ViewKey {
        self.key
    }

    /// How many frames in a row the view rendered before this one with the
    /// same shape: 0 on its first frame and on the frame after a reset.
    pub fn frame_index(&self) -> u64 {
        self.frame_index
    }

    /// Whether the view rendered the frame before with the same shape, so
    /// what it kept then applies now.
    pub fn is_valid(&self) -> bool {
        self.frame_index > 0
    }

    /// The view-projection the view rendered its previous frame with.
    pub fn previous_view_projection(&self) -> Option<Mat4> {
        self.previous_view_projection
    }

    /// The texture the view's graph kept under `name` in its previous
    /// frame, with [`RenderGraph::keep_texture`](crate::RenderGraph::keep_texture).
    pub fn texture(&self, name: &str) -> Option<TextureHandle> {
        self.textures
            .iter()
            .find(|(kept, _)| kept == name)
            .map(|&(_, texture)| texture)
    }

    /// What the view's features hold for it, which outlasts a change of
    /// shape.
    pub fn state(&self) -> &ViewState {
        &self.state
    }
}

struct ViewEntry {
    shape: ViewShape,
    frame_index: u64,
    view_projection: Option<Mat4>,
    previous_view_projection: Option<Mat4>,
    jitter: Vec2,
    previous_jitter: Vec2,
    textures: Vec<(String, TextureHandle)>,
    state: ViewState,
    rendered: bool,
    cut_pending: bool,
}

/// The history of every view rendered in the last frame. Each output a
/// frame renders is a frame of its view; a view no output rendered in a
/// frame is forgotten when the frame ends, as its camera was removed,
/// turned off or skipped the frame.
#[derive(Default)]
pub struct ViewHistoryStore {
    views: HashMap<ViewKey, ViewEntry>,
}

impl Resource for ViewHistoryStore {}

impl ViewHistoryStore {
    /// Start a frame of the view `key`, rendered with `shape` and
    /// `view_projection`. The view goes on with its history when it has
    /// the same shape as in its last frame, and starts it over otherwise.
    pub fn begin(
        &mut self,
        key: ViewKey,
        shape: ViewShape,
        view_projection: Option<Mat4>,
        pool: &mut TexturePool,
    ) -> CurrentViewHistory {
        let entry = match self.views.entry(key) {
            Entry::Occupied(entry) => {
                let entry = entry.into_mut();
                let cut = std::mem::take(&mut entry.cut_pending);
                if entry.shape == shape && !cut {
                    entry.frame_index += 1;
                    entry.previous_view_projection = entry.view_projection;
                    entry.previous_jitter = entry.jitter;
                } else {
                    release(&mut entry.textures, pool);
                    entry.shape = shape;
                    entry.frame_index = 0;
                    entry.previous_view_projection = None;
                    entry.previous_jitter = Vec2::ZERO;
                    if cut {
                        entry.state = ViewState::default();
                    }
                }
                entry
            }
            Entry::Vacant(entry) => entry.insert(ViewEntry {
                shape,
                frame_index: 0,
                view_projection: None,
                previous_view_projection: None,
                jitter: Vec2::ZERO,
                previous_jitter: Vec2::ZERO,
                textures: Vec::new(),
                state: ViewState::default(),
                rendered: false,
                cut_pending: false,
            }),
        };
        entry.view_projection = view_projection;
        entry.jitter = Vec2::ZERO;
        entry.rendered = true;
        entry
            .state
            .get_or_default::<crate::RenderConvergence>()
            .begin_frame(entry.frame_index > 0, view_projection);
        CurrentViewHistory {
            key,
            frame_index: entry.frame_index,
            previous_view_projection: entry.previous_view_projection,
            textures: entry.textures.clone(),
            state: entry.state.clone(),
        }
    }

    /// Jitter the projection of the view `key` in the frame [`Self::begin`]
    /// started, when `jitters`: on every frame of its history but the
    /// first, to the next point of its sequence. Returns the jitter of this
    /// frame and of the frame before, in clip space.
    pub(crate) fn jitter(&mut self, key: &ViewKey, jitters: bool) -> (Vec2, Vec2) {
        let Some(entry) = self.views.get_mut(key) else {
            return (Vec2::ZERO, Vec2::ZERO);
        };
        if jitters && entry.frame_index > 0 {
            let ViewShape {
                render_size,
                output_size,
                ..
            } = entry.shape;
            let phases = jitter_phase_count(render_size, output_size);
            entry.jitter = jitter_clip(jitter_pixels(entry.frame_index, phases), render_size);
        }
        (entry.jitter, entry.previous_jitter)
    }

    /// Hold `textures`, which the graph of the view `key` kept this frame,
    /// for the view's next frame, and return what it kept before to `pool`.
    pub fn keep(
        &mut self,
        key: ViewKey,
        mut textures: Vec<(String, TextureHandle)>,
        pool: &mut TexturePool,
    ) {
        match self.views.get_mut(&key) {
            Some(entry) => {
                release(&mut entry.textures, pool);
                entry.textures = textures;
            }
            None => release(&mut textures, pool),
        }
    }

    /// Restart every output of `camera` when it next renders, including
    /// features that were inactive when the cut was requested.
    pub fn cut_camera(&mut self, camera: Entity) {
        for (key, entry) in &mut self.views {
            if key.camera == Some(camera) {
                entry.cut_pending = true;
                entry
                    .state
                    .get_or_default::<crate::RenderConvergence>()
                    .invalidate();
            }
        }
    }

    /// End a frame, forgetting each view no output rendered in it.
    pub fn end_frame(&mut self, pool: &mut TexturePool) {
        self.views.retain(|_, entry| {
            let rendered = std::mem::take(&mut entry.rendered);
            if !rendered {
                release(&mut entry.textures, pool);
            }
            rendered
        });
    }

    /// Whether the store holds the history of the view `key`.
    pub fn contains(&self, key: &ViewKey) -> bool {
        self.views.contains_key(key)
    }

    /// What the features of the view `key` hold for it.
    pub fn state(&self, key: &ViewKey) -> Option<&ViewState> {
        self.views.get(key).map(|entry| &entry.state)
    }

    /// Whether a last-rendered view requests more frames to converge.
    pub fn needs_more_frames(&self) -> bool {
        self.states().any(|(_, state)| {
            state
                .get::<crate::RenderConvergence>()
                .is_some_and(|state| !state.is_converged())
        })
    }

    /// Whether a last-rendered view has finite accumulation still to finish.
    /// Ongoing animation remains visible to needs_more_frames.
    pub fn needs_more_convergence_frames(&self) -> bool {
        self.states().any(|(_, state)| {
            state
                .get::<crate::RenderConvergence>()
                .is_some_and(|state| state.finite_remaining_frames() != 0)
        })
    }

    /// Notify each view that scene content changed.
    pub fn invalidate_convergence(&self) {
        for (_, state) in self.states() {
            state
                .get_or_default::<crate::RenderConvergence>()
                .invalidate();
        }
    }

    /// Each view the store holds, with what its features hold for it.
    pub fn states(&self) -> impl Iterator<Item = (&ViewKey, &ViewState)> {
        self.views.iter().map(|(key, entry)| (key, &entry.state))
    }
}

fn release(textures: &mut Vec<(String, TextureHandle)>, pool: &mut TexturePool) {
    for (_, texture) in textures.drain(..) {
        pool.release(texture);
    }
}

/// Run `f` with the world's texture pool. A world without one holds no
/// pooled textures to return.
fn with_texture_pool<R>(world: &mut World, f: impl FnOnce(&mut TexturePool) -> R) -> R {
    match world.get_resource_mut::<TexturePool>() {
        Some(pool) => f(pool),
        None => f(&mut TexturePool::new()),
    }
}

/// Start the frame of the view `key` an output renders with `shape`, as
/// its [`CurrentViewHistory`], and resolve the world's current view against
/// it: its previous frame, and the jitter of its projection when `jitters`.
/// Without a [`ViewHistoryStore`] no view keeps a history.
pub(crate) fn begin_view_history(
    world: &mut World,
    key: ViewKey,
    shape: ViewShape,
    jitters: bool,
    capture: bool,
) {
    if capture {
        world.remove_resource::<CurrentViewHistory>();
        return;
    }
    let Some(mut store) = world.remove_resource::<ViewHistoryStore>() else {
        world.remove_resource::<CurrentViewHistory>();
        return;
    };
    let view = world.get_resource::<CurrentRenderView>().map(|view| *view);
    let view_projection = view.map(|view| view.unjittered_view_projection);
    let history = with_texture_pool(world, |pool| store.begin(key, shape, view_projection, pool));
    let (jitter, previous_jitter) = store.jitter(&key, jitters);
    if let Some(view) = view {
        world.insert_resource(view.resolved(
            history.previous_view_projection(),
            jitter,
            previous_jitter,
        ));
    }
    world.insert_resource(store);
    world.insert_resource(history);
}

/// Hold the textures the graph of the view `key` kept for its next frame.
pub(crate) fn keep_view_history(
    world: &mut World,
    key: ViewKey,
    mut textures: Vec<(String, TextureHandle)>,
    capture: bool,
) {
    if capture {
        with_texture_pool(world, |pool| release(&mut textures, pool));
        return;
    }
    let Some(mut store) = world.remove_resource::<ViewHistoryStore>() else {
        with_texture_pool(world, |pool| release(&mut textures, pool));
        return;
    };
    with_texture_pool(world, |pool| store.keep(key, textures, pool));
    world.insert_resource(store);
}

/// Frame-end system: forget the views no output rendered this frame.
pub fn end_view_history_frame(world: &mut World) {
    let Some(mut store) = world.remove_resource::<ViewHistoryStore>() else {
        return;
    };
    with_texture_pool(world, |pool| store.end_frame(pool));
    world.insert_resource(store);
}

#[cfg(test)]
#[path = "tests/view_history/mod.rs"]
mod tests;
