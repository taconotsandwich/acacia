use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! graph_id {
    ($name:ident) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            pub const NIL: Self = Self(Uuid::nil());

            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }

            pub const fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            /// The id whose 128 bits are `value`, for ids a compiler
            /// derives from others.
            pub const fn from_u128(value: u128) -> Self {
                Self(Uuid::from_u128(value))
            }

            pub const fn value(self) -> Uuid {
                self.0
            }

            pub const fn is_nil(self) -> bool {
                self.0.is_nil()
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let simple = self.0.simple().to_string();
                write!(f, "{}({})", stringify!($name), &simple[..8])
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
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

graph_id!(GraphId);
graph_id!(NodeId);
graph_id!(PortId);
graph_id!(EdgeId);
graph_id!(VariableId);
graph_id!(GroupId);
graph_id!(NoteId);
graph_id!(TransactionId);

/// A type-safe target used by selection, diagnostics, changes, and debug maps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum GraphElementId {
    Node(NodeId),
    Port(PortId),
    Edge(EdgeId),
    Variable(VariableId),
    Group(GroupId),
    Note(NoteId),
}

impl fmt::Display for GraphElementId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Node(id) => write!(f, "node {id}"),
            Self::Port(id) => write!(f, "port {id}"),
            Self::Edge(id) => write!(f, "edge {id}"),
            Self::Variable(id) => write!(f, "variable {id}"),
            Self::Group(id) => write!(f, "group {id}"),
            Self::Note(id) => write!(f, "note {id}"),
        }
    }
}

impl GraphElementId {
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

#[cfg(test)]
#[path = "tests/ids/mod.rs"]
mod tests;
