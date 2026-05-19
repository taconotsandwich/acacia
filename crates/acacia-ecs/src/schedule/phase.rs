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
