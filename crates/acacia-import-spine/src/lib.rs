//! Spine 4.2 `.atlas`, `.spine-json`, and `.skel` importer targeting Acacia's
//! native `Skeleton2D`, `Skin2D`, and `AnimationClip2D` assets.

#![forbid(unsafe_code)]

pub mod atlas;
pub mod convert;
pub mod importer;
pub mod json;
pub mod model;
pub mod skel;

pub use atlas::{
    SpineAtlas, SpineAtlasError, SpineAtlasFilter, SpineAtlasFormat, SpineAtlasPage, SpineAtlasRegion,
    SpineAtlasRepeat, parse_spine_atlas,
};
pub use convert::{SpineConvertContext, SpineConvertError, SpineConvertedAssets, convert_spine_data};
pub use importer::{
    SPINE_IMPORTER_ALGORITHM, SpineImportSettings, SpineImporter, decode_spine_settings, register,
    spine_import_settings_schema,
};
pub use json::parse_spine_json;
pub use model::{
    SpineAnimation, SpineAttachment, SpineBone, SpineCurveKey, SpineCurveSegment, SpineData, SpineDeformKey,
    SpineDrawOrderKey, SpineEventData, SpineEventKey, SpineFormatError, SpineHeader, SpineIKConstraint, SpineIKKey,
    SpinePathConstraint, SpinePhysicsConstraint, SpineSequence, SpineSequenceKey, SpineSkin, SpineSkinAttachment,
    SpineSlot, SpineTimeline, SpineTransformConstraint, SpineVertexWeight, SpineVertices,
};
pub use skel::parse_spine_skel;
