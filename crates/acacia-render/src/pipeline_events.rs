//! Frame and per-camera render pipeline lifecycle events.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use acacia_ecs::{Resource, World};

use crate::script_feature::AcaciaRenderCamera;

/// Lifecycle hook emitted by the render pipeline during each frame and camera render.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RenderPipelineEventKind {
    /// Fired once at the start of a frame before any cameras render.
    BeginFrameRendering = 0,
    /// Fired once at the end of a frame after all cameras finish rendering.
    EndFrameRendering = 1,
    /// Fired before each individual camera output begins rendering.
    BeginCameraRendering = 2,
    /// Fired after each individual camera output finishes rendering.
    EndCameraRendering = 3,
}

/// Payload delivered to [`RenderPipelineEvents`] subscribers.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderPipelineEvent {
    kind: RenderPipelineEventKind,
    camera: Option<AcaciaRenderCamera>,
}

impl RenderPipelineEvent {
    pub(crate) fn frame(kind: RenderPipelineEventKind) -> Self {
        Self { kind, camera: None }
    }

    pub(crate) fn camera_event(kind: RenderPipelineEventKind, camera: AcaciaRenderCamera) -> Self {
        Self {
            kind,
            camera: Some(camera),
        }
    }

    /// Which lifecycle point fired this event.
    pub const fn kind(&self) -> RenderPipelineEventKind {
        self.kind
    }

    /// The camera being rendered for camera lifecycle events, or `None` for frame events.
    pub fn camera(&self) -> Option<&AcaciaRenderCamera> {
        self.camera.as_ref()
    }
}

/// Host callback installed by scripting hosts (such as the C# bridge) to
/// receive native [`RenderPipelineEvent`] notifications.
pub trait RenderPipelineEventCallback: Send + Sync + 'static {
    fn on_event(&self, event: &RenderPipelineEvent);
}

type EventHandler = Arc<dyn Fn(&RenderPipelineEvent) + Send + Sync>;

struct RenderPipelineEventState {
    next_id: u64,
    handlers: Vec<(u64, RenderPipelineEventKind, EventHandler)>,
    host: Option<Arc<dyn RenderPipelineEventCallback>>,
}

impl Default for RenderPipelineEventState {
    fn default() -> Self {
        Self {
            next_id: 1,
            handlers: Vec::new(),
            host: None,
        }
    }
}

/// ECS resource managing subscriptions to render pipeline frame and camera
/// lifecycle hooks (`BeginFrameRendering`, `EndFrameRendering`,
/// `BeginCameraRendering`, `EndCameraRendering`).
#[derive(Clone, Default)]
pub struct RenderPipelineEvents {
    inner: Arc<Mutex<RenderPipelineEventState>>,
}

impl Resource for RenderPipelineEvents {}

impl RenderPipelineEvents {
    /// Subscribe `handler` to events of `kind`, returning a non-zero
    /// subscription ID that can be passed to [`Self::unsubscribe`].
    pub fn subscribe(
        &self,
        kind: RenderPipelineEventKind,
        handler: impl Fn(&RenderPipelineEvent) + Send + Sync + 'static,
    ) -> u64 {
        let mut state = self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let id = state.next_id;
        state.next_id = id.wrapping_add(1).max(1);
        state.handlers.push((id, kind, Arc::new(handler)));
        id
    }

    /// Remove a previously registered subscription by ID. Returns `true` if a
    /// matching subscription existed and was removed.
    pub fn unsubscribe(&self, id: u64) -> bool {
        let removed = {
            let mut state = self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            state
                .handlers
                .iter()
                .position(|(candidate, _, _)| *candidate == id)
                .map(|index| state.handlers.remove(index))
        };
        removed.is_some()
    }

    pub(crate) fn set_host(&self, host: Option<Arc<dyn RenderPipelineEventCallback>>) {
        let mut state = self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.host = host;
    }

    pub(crate) fn emit(&self, event: &RenderPipelineEvent) {
        let (handlers, host) = {
            let state = self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let handlers: Vec<EventHandler> = state
                .handlers
                .iter()
                .filter(|(_, kind, _)| *kind == event.kind)
                .map(|(_, _, handler)| Arc::clone(handler))
                .collect();
            (handlers, state.host.clone())
        };
        for handler in handlers {
            if catch_unwind(AssertUnwindSafe(|| handler(event))).is_err() {
                tracing::warn!(kind = ?event.kind, "render pipeline event handler panicked");
            }
        }
        if let Some(host) = host
            && catch_unwind(AssertUnwindSafe(|| host.on_event(event))).is_err()
        {
            tracing::warn!(kind = ?event.kind, "render pipeline event host callback panicked");
        }
    }
}

/// Convert a raw `u8` discriminant into [`RenderPipelineEventKind`].
pub const fn render_pipeline_event_kind_from_u8(value: u8) -> Option<RenderPipelineEventKind> {
    match value {
        0 => Some(RenderPipelineEventKind::BeginFrameRendering),
        1 => Some(RenderPipelineEventKind::EndFrameRendering),
        2 => Some(RenderPipelineEventKind::BeginCameraRendering),
        3 => Some(RenderPipelineEventKind::EndCameraRendering),
        _ => None,
    }
}

/// Install a host callback that receives every [`RenderPipelineEvent`] emitted
/// for `world`. Ensures [`RenderPipelineEvents`] exists as a resource.
pub fn install_render_pipeline_event_host(world: &mut World, callback: Arc<dyn RenderPipelineEventCallback>) {
    if world.get_resource::<RenderPipelineEvents>().is_none() {
        world.insert_resource(RenderPipelineEvents::default());
    }
    world.resource::<RenderPipelineEvents>().set_host(Some(callback));
}

/// Clear any host callback installed on `world`'s [`RenderPipelineEvents`].
pub fn clear_render_pipeline_event_host(world: &mut World) {
    if let Some(events) = world.get_resource::<RenderPipelineEvents>() {
        events.set_host(None);
    }
}

/// Emit `event` to every Rust subscriber and installed host callback on `world`.
pub fn emit_render_pipeline_event(world: &World, event: &RenderPipelineEvent) {
    if let Some(events) = world.get_resource::<RenderPipelineEvents>() {
        events.emit(event);
    }
}

#[cfg(test)]
#[path = "tests/pipeline_events/mod.rs"]
mod tests;
