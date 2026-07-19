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

            pub const fn uuid(self) -> Uuid {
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

impl GraphElementId {
    pub const fn uuid(self) -> Uuid {
        match self {
            Self::Node(id) => id.uuid(),
            Self::Port(id) => id.uuid(),
            Self::Edge(id) => id.uuid(),
            Self::Variable(id) => id.uuid(),
            Self::Group(id) => id.uuid(),
            Self::Note(id) => id.uuid(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_id_round_trip() {
        #[derive(Serialize, Deserialize)]
        struct Wrapper {
            id: NodeId,
        }

        let id = NodeId::new();
        assert_eq!(id.to_string().parse::<NodeId>().unwrap(), id);
        assert_eq!(
            toml::from_str::<Wrapper>(&format!("id = \"{id}\""))
                .unwrap()
                .id,
            id
        );
    }

    #[test]
    fn element_exposes_underlying_uuid() {
        let id = PortId::new();
        assert_eq!(GraphElementId::Port(id).uuid(), id.uuid());
    }
}
