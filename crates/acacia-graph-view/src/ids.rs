use std::{fmt, str::FromStr};

use uuid::Uuid;

macro_rules! graph_view_id {
    ($name:ident) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(Uuid);

        impl $name {
            pub const NIL: Self = Self(Uuid::nil());

            pub const fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            pub const fn value(self) -> Uuid {
                self.0
            }

            pub const fn is_nil(self) -> bool {
                self.0.is_nil()
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                let simple = self.0.simple().to_string();
                write!(formatter, "{}({})", stringify!($name), &simple[..8])
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, formatter)
            }
        }

        impl FromStr for $name {
            type Err = uuid::Error;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Ok(Self(Uuid::parse_str(value)?))
            }
        }
    };
}

graph_view_id!(GraphViewGraphId);
graph_view_id!(GraphViewNodeId);
graph_view_id!(GraphViewPortId);
graph_view_id!(GraphViewEdgeId);
graph_view_id!(GraphViewVariableId);
graph_view_id!(GraphViewGroupId);
graph_view_id!(GraphViewNoteId);

/// Stable target shared by selection, diagnostics, and live telemetry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GraphViewElementId {
    Node(GraphViewNodeId),
    Port(GraphViewPortId),
    Edge(GraphViewEdgeId),
    Variable(GraphViewVariableId),
    Group(GraphViewGroupId),
    Note(GraphViewNoteId),
}

impl GraphViewElementId {
    pub const fn value(self) -> Uuid {
        match self {
            Self::Node(id) => id.value(),
            Self::Port(id) => id.value(),
            Self::Edge(id) => id.value(),
            Self::Variable(id) => id.value(),
            Self::Group(id) => id.value(),
            Self::Note(id) => id.value(),
        }
    }
}
