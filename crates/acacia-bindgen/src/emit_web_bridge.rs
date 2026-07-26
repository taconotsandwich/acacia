use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;

use crate::loader::ApiModel;
use crate::schema::{parse_asset_ref, FunctionDesc, ParamDesc, TypeDef, TypeKind};
use crate::type_size::{
    field_alignment, field_size, parse_fixed_array, primitive_size, to_screaming_snake_case,
    to_snake_case, FieldSize,
};

include!("emit_web_bridge/emitters.rs");
include!("emit_web_bridge/lowering.rs");
include!("emit_web_bridge/types.rs");
include!("emit_web_bridge/runtime.rs");
#[cfg(test)]
mod tests {
    include!("emit_web_bridge/tests/emission.rs");
    include!("emit_web_bridge/tests/runtime.rs");
    include!("emit_web_bridge/tests/web_manifest.rs");
}
