#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditorTool {
    Select,
    Move,
    Rotate,
    Scale,
}

impl EditorTool {
    pub fn from_id(value: &str) -> Option<Self> {
        match value {
            "select" => Some(Self::Select),
            "move" => Some(Self::Move),
            "rotate" => Some(Self::Rotate),
            "scale" => Some(Self::Scale),
            _ => None,
        }
    }

    pub fn id(&self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Move => "move",
            Self::Rotate => "rotate",
            Self::Scale => "scale",
        }
    }

    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Move => "Move",
            Self::Rotate => "Rotate",
            Self::Scale => "Scale",
        }
    }
}
