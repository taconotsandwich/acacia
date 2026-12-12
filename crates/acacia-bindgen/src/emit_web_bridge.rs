use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;

use crate::loader::ApiModel;
use crate::schema::{FunctionDesc, ParamDesc, TypeDef, TypeKind, parse_asset_ref, parse_fn_pointer};
use crate::type_size::{
    FieldSize, field_alignment, field_size, parse_fixed_array, primitive_size, to_screaming_snake_case, to_snake_case,
};

include!("../../acacia-audio-plugin-api/src/processor_abi_version.rs");

include!("emit_web_bridge/emitters.rs");
include!("emit_web_bridge/lowering.rs");
include!("emit_web_bridge/types.rs");
include!("emit_web_bridge/audio_processors.rs");
include!("emit_web_bridge/runtime.rs");
#[cfg(test)]
#[path = "tests/emit_web_bridge/mod.rs"]
mod tests;
