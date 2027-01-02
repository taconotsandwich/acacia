#[cfg(feature = "dimension-3d")]
use super::NodeRootPlacement;
use super::components::load_node;
#[cfg(feature = "managed-scripting")]
use super::components::load_node_file;
#[cfg(any(feature = "managed-scripting", feature = "dimension-3d"))]
use super::components::load_node_with_resolver;
use super::format::parse_node_file;
#[cfg(feature = "dimension-3d")]
use super::instantiate::instantiate_node_asset;
#[cfg(feature = "managed-scripting")]
use super::instantiate::instantiate_node_asset_with_sources;
#[cfg(feature = "managed-scripting")]
use super::instantiate::instantiate_node_file;
use super::instantiate::instantiate_node_file_with_sources;
#[cfg(feature = "managed-scripting")]
use super::remap::remap_node_ref_fields;
use super::validation::NodeInstantiationOptions;
#[cfg(feature = "managed-scripting")]
use super::validation::prepare_reference_tables;
#[cfg(any(feature = "managed-scripting", feature = "dimension-3d"))]
use acacia_api_desc::DescriptorKey;
use acacia_core::__private::collections::HashMap;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[cfg(feature = "dimension-3d")]
use acacia_core::engine::ToGlam;
use acacia_core::{AssetId, Entity};
#[cfg(any(feature = "managed-scripting", all(feature = "scripting", feature = "dimension-3d")))]
use acacia_script_fields::PendingScriptFields;
use uuid::Uuid;

use crate::NODE_FILE_FORMAT as NODE_FORMAT;
use crate::error::NodeError;
#[cfg(feature = "dimension-3d")]
use crate::file::NodeData;
use crate::file::NodeFile;
#[cfg(feature = "dimension-3d")]
use crate::file::transforms::TransformData3D;
use crate::instance::{NodeInstance, NodeInstanceSource};
#[cfg(feature = "dimension-3d")]
use crate::node_instance::OVERRIDE_SCHEMA;
use crate::plugin::NodeDimension;

include!("part_1.rs");
include!("part_2.rs");
include!("part_3.rs");
include!("part_4.rs");
include!("part_5.rs");
include!("part_6.rs");
include!("part_7.rs");
include!("former_names.rs");

mod reserved;
