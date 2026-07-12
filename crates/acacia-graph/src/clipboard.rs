use acacia_api_desc::DescriptorRef;
use serde::{Deserialize, Serialize};

use crate::{GraphEdge, GraphGroup, GraphNode, GraphNote, GraphVariable, OpaqueTable};

pub const GRAPH_CLIPBOARD_MIME: &str = "application/x-acacia-graph+toml";
pub const GRAPH_CLIPBOARD_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphFragment {
    pub format_version: u32,
    #[serde(with = "crate::descriptor::descriptor_ref_serde")]
    pub domain: DescriptorRef,
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    #[serde(default)]
    pub edges: Vec<GraphEdge>,
    #[serde(default)]
    pub variables: Vec<GraphVariable>,
    #[serde(default)]
    pub groups: Vec<GraphGroup>,
    #[serde(default)]
    pub notes: Vec<GraphNote>,
    #[serde(default)]
    pub extensions: OpaqueTable,
}

impl GraphFragment {
    pub fn new(domain: DescriptorRef) -> Self {
        Self {
            format_version: GRAPH_CLIPBOARD_VERSION,
            domain,
            nodes: Vec::new(),
            edges: Vec::new(),
            variables: Vec::new(),
            groups: Vec::new(),
            notes: Vec::new(),
            extensions: OpaqueTable::new(),
        }
    }

    pub fn to_toml(&self) -> Result<String, GraphClipboardError> {
        Ok(toml::to_string_pretty(self)?)
    }

    pub fn from_toml(source: &str) -> Result<Self, GraphClipboardError> {
        let fragment: Self = toml::from_str(source)?;
        if fragment.format_version != GRAPH_CLIPBOARD_VERSION {
            return Err(GraphClipboardError::UnsupportedVersion {
                actual: fragment.format_version,
            });
        }
        Ok(fragment)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GraphClipboardError {
    #[error("failed to decode Graph clipboard TOML: {0}")]
    Decode(#[from] toml::de::Error),
    #[error("failed to encode Graph clipboard TOML: {0}")]
    Encode(#[from] toml::ser::Error),
    #[error("Graph clipboard version {actual} is unsupported")]
    UnsupportedVersion { actual: u32 },
}
