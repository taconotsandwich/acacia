/// Execution phases within a single frame. Phases run in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Phase {
    EarlyUpdate,
    FixedUpdate,
    Update,
    LateUpdate,
    PreRender,
    Render,
    PostRender,
}

/// Which half of a frame schedule should execute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameExecution {
    UpdateAndRender,
    UpdateOnly,
    RenderOnly,
}

impl FrameExecution {
    pub const fn updates(self) -> bool {
        matches!(self, Self::UpdateAndRender | Self::UpdateOnly)
    }

    pub const fn renders(self) -> bool {
        matches!(self, Self::UpdateAndRender | Self::RenderOnly)
    }

    pub(crate) const fn includes(self, phase: Phase) -> bool {
        match phase {
            Phase::EarlyUpdate | Phase::FixedUpdate | Phase::Update | Phase::LateUpdate => {
                self.updates()
            }
            Phase::PreRender | Phase::Render | Phase::PostRender => self.renders(),
        }
    }
}

impl Phase {
    pub fn all_in_order() -> &'static [Phase] {
        &[
            Phase::EarlyUpdate,
            Phase::FixedUpdate,
            Phase::Update,
            Phase::LateUpdate,
            Phase::PreRender,
            Phase::Render,
            Phase::PostRender,
        ]
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Phase::EarlyUpdate => "EarlyUpdate",
            Phase::FixedUpdate => "FixedUpdate",
            Phase::Update => "Update",
            Phase::LateUpdate => "LateUpdate",
            Phase::PreRender => "PreRender",
            Phase::Render => "Render",
            Phase::PostRender => "PostRender",
        }
    }
}
