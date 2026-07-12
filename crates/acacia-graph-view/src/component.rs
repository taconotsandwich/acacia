use acacia_ecs::Component;
use acacia_loader::Handle;

use crate::{GraphViewAsset, GraphViewState};

/// Runtime presentation component consumed by a UI projection layer.
///
/// It owns only an immutable asset handle and transient presentation state.
/// There is deliberately no authoring document or topology edit surface.
pub struct GraphView {
    asset: Handle<GraphViewAsset>,
    state: GraphViewState,
}

impl GraphView {
    pub fn new(asset: Handle<GraphViewAsset>) -> Self {
        Self {
            asset,
            state: GraphViewState::default(),
        }
    }

    pub fn asset(&self) -> &Handle<GraphViewAsset> {
        &self.asset
    }

    pub fn state(&self) -> &GraphViewState {
        &self.state
    }

    /// Mutable access is limited to `GraphViewState`, whose API permits only
    /// pan, zoom, selection, hover, and telemetry updates.
    pub fn state_mut(&mut self) -> &mut GraphViewState {
        &mut self.state
    }
}

impl Component for GraphView {
    fn name() -> &'static str {
        "GraphView"
    }
}
