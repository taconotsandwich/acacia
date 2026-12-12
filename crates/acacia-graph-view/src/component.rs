use acacia_ecs::{Component, ComponentClone};
use acacia_loader::Handle;

use crate::{GraphView, GraphViewState};

/// Runtime presentation component consumed by a UI projection layer.
///
/// It owns only an immutable asset handle and transient presentation state.
/// There is deliberately no authoring document or topology edit surface.
#[derive(Clone)]
pub struct GraphViewer {
    asset: Handle<GraphView>,
    state: GraphViewState,
}

impl GraphViewer {
    pub fn new(asset: Handle<GraphView>) -> Self {
        Self {
            asset,
            state: GraphViewState::default(),
        }
    }

    pub fn asset(&self) -> &Handle<GraphView> {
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

impl Component for GraphViewer {
    const CLONE: ComponentClone<Self> = ComponentClone::copy();

    fn name() -> &'static str {
        "GraphViewer"
    }
}
