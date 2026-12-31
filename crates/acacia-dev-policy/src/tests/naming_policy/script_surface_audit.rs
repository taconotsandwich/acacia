use std::collections::{BTreeMap, BTreeSet};

use crate::naming_policy::rust_public_api::glam_types::{collect_mentioned_glam_types, glam_type_entries};
use crate::naming_policy::script_crates::{derive_crate_features, features_for_crate, merge_resolved_features};
use crate::naming_policy::script_surface_audit::closure::check_closure;
use crate::naming_policy::script_surface_audit::doc_hidden::check_doc_hidden_sources;
use crate::naming_policy::script_surface_audit::{
    CrateScriptApi, RULE_CLOSURE, RULE_DOC_HIDDEN, RULE_WORLD_PUB_FIELDS, check_world_pub_fields,
};

#[test]
fn catalog_feature_merge_drops_default_and_host_only_backends() {
    let runtime = BTreeMap::from([
        (
            "acacia-input".to_owned(),
            BTreeSet::from(["default".to_owned(), "action-maps".to_owned(), "gilrs".to_owned()]),
        ),
        (
            "acacia-audio-device".to_owned(),
            BTreeSet::from([
                "asio".to_owned(),
                "jack".to_owned(),
                "pipewire".to_owned(),
                "pulseaudio".to_owned(),
                "script-bridge".to_owned(),
                "web-worklet".to_owned(),
            ]),
        ),
        (
            "acacia-winit".to_owned(),
            BTreeSet::from([
                "x11".to_owned(),
                "wayland".to_owned(),
                "wayland-decorations".to_owned(),
                "accessibility".to_owned(),
            ]),
        ),
    ]);
    let facade = BTreeMap::from([(
        "acacia-input".to_owned(),
        BTreeSet::from(["action-maps".to_owned(), "rfd".to_owned()]),
    )]);

    let merged = merge_resolved_features([runtime, facade]);
    assert_eq!(features_for_crate(&merged, "acacia-input"), "action-maps");
    assert_eq!(features_for_crate(&merged, "acacia-audio-device"), "script-bridge");
    assert_eq!(features_for_crate(&merged, "acacia-winit"), "");
}

#[test]
fn workspace_catalog_features_cover_script_crates_without_host_backends() {
    let root = acacia_dev_support::workspace_root().expect("workspace root");
    let derived = derive_crate_features(&root).expect("derive catalog features");

    let input_features = features_for_crate(&derived, "acacia-input");
    assert!(input_features.contains("action-maps"), "got: {input_features}");
    assert!(!input_features.contains("gilrs"), "got: {input_features}");

    let audio_features = features_for_crate(&derived, "acacia-audio-device");
    assert!(audio_features.contains("script-bridge"), "got: {audio_features}");
    assert!(audio_features.contains("convolution"), "got: {audio_features}");
    let facade_audio = features_for_crate(&derived, "acacia-audio");
    assert!(
        facade_audio.split(',').any(|feature| feature == "wav"),
        "got: {facade_audio}"
    );
    for banned in ["asio", "jack", "pipewire", "pulseaudio", "web-worklet"] {
        assert!(
            !audio_features.contains(banned),
            "unexpected `{banned}` in {audio_features}"
        );
    }

    assert_eq!(features_for_crate(&derived, "acacia-test"), "native");
    let host_features = features_for_crate(&derived, "acacia-script-host");
    assert!(
        host_features.split(',').any(|feature| feature == "test-harness"),
        "got: {host_features}"
    );
}

#[test]
fn glam_collection_only_picks_script_api_references_and_emits_type_only_entries() {
    let api_text = r#"
pub struct acacia_physics2d::script::Body2D
pub acacia_physics2d::script::Body2D::freeze_axes: glam::bool::bvec2::BVec2
impl acacia_physics2d::Body2D
pub fn acacia_physics2d::Body2D::velocity(&self) -> glam::f32::vec2::Vec2
pub struct acacia_physics2d::InternalDebug
pub acacia_physics2d::InternalDebug::matrix: glam::f32::mat4::Mat4
pub fn acacia_physics2d::script::origin() -> glam::f32::vec3::Vec3
pub const acacia_physics2d::script::UP: glam::f32::vec3::Vec3
pub const acacia_physics2d::INTERNAL_QUAT: glam::f32::quat::Quat
"#;
    let script_types = BTreeSet::from(["Body2D".to_owned()]);
    let mentioned = collect_mentioned_glam_types(api_text, &script_types);
    assert_eq!(
        mentioned,
        BTreeSet::from(["BVec2".to_owned(), "Vec2".to_owned(), "Vec3".to_owned()])
    );

    let entries = glam_type_entries(&mentioned);
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().all(|e| {
        e.crate_name == "glam"
            && e.target_assembly == "Acacia.Engine"
            && e.kind == "struct"
            && e.member_name.is_empty()
            && e.detail.is_empty()
            && e.is_script_api
    }));
    let names: Vec<&str> = entries.iter().map(|e| e.type_name.as_str()).collect();
    assert_eq!(names, vec!["BVec2", "Vec2", "Vec3"]);
}

#[test]
fn closure_check_accepts_allowed_types_and_same_crate_engine_seal() {
    let other_exports = BTreeSet::from(["SharedHandle".to_owned()]);
    let main_exports = BTreeSet::from([
        "Material".to_owned(),
        "Config".to_owned(),
        "Mode".to_owned(),
        "Wrapper".to_owned(),
    ]);
    let other_api = "pub struct acacia_other::script::SharedHandle\n";
    let main_api = r#"
pub trait acacia_demo::script::Material: acacia_demo::engine::MaterialSeal + core::fmt::Debug
pub fn acacia_demo::Material::id(&self) -> uuid::Uuid
pub struct acacia_demo::script::Config
pub acacia_demo::script::Config::offset: glam::f32::vec3::Vec3
pub acacia_demo::script::Config::name: alloc::string::String
pub acacia_demo::script::Config::handle: acacia_other::script::SharedHandle
pub enum acacia_demo::script::Mode
pub acacia_demo::script::Mode::Count(std::collections::HashMap<alloc::string::String, usize>)
pub struct acacia_demo::script::Wrapper
impl core::ops::deref::Deref for acacia_demo::script::Wrapper
pub type acacia_demo::script::Wrapper::Target = acacia_demo::script::Config
pub fn acacia_demo::script::make<T: core::clone::Clone>(T) -> core::option::Option<acacia_demo::script::Config>
"#;

    let violations = check_closure(&[
        CrateScriptApi {
            package: "acacia-other",
            exported_names: &other_exports,
            foreign_sources: &BTreeMap::new(),
            public_api_text: other_api,
        },
        CrateScriptApi {
            package: "acacia-demo",
            exported_names: &main_exports,
            foreign_sources: &BTreeMap::new(),
            public_api_text: main_api,
        },
    ]);
    assert!(violations.is_empty(), "unexpected violations: {violations:?}");
}

#[test]
fn closure_check_handles_qualified_impl_generics_self_projections_and_bitflags_iter() {
    let other_exports = BTreeSet::from(["SettingBlock".to_owned()]);
    let main_exports = BTreeSet::from([
        "TweenClip".to_owned(),
        "ZoneProfile".to_owned(),
        "PhysicsDebugFlags".to_owned(),
    ]);
    let other_api = "pub struct acacia_core::setting::block::SettingBlock\n";
    let main_api = concat!(
        "pub struct acacia_demo::script::TweenClip\n",
        "impl acacia_demo::TweenClip\n",
        "pub fn acacia_demo::TweenClip::to_vec2<impl core::convert::Into<glam::f32::vec2::Vec2>>",
        "(&mut self, impl core::convert::Into<glam::f32::vec2::Vec2>) -> &mut Self\n",
        "pub fn acacia_demo::TweenClip::with_block<",
        "impl core::convert::Into<acacia_core::setting::block::SettingBlock>>",
        "(&mut self, impl core::convert::Into<acacia_core::setting::block::SettingBlock>) -> &mut Self\n",
        "pub struct acacia_demo::script::ZoneProfile\n",
        "impl core::str::traits::FromStr for acacia_demo::ZoneProfile\n",
        "pub type acacia_demo::ZoneProfile::Err = Self::Error\n",
        "pub fn acacia_demo::ZoneProfile::from_str(&str) -> core::result::Result<Self, Self::Error>\n",
        "pub struct acacia_demo::script::PhysicsDebugFlags\n",
        "impl acacia_demo::PhysicsDebugFlags\n",
        "pub fn acacia_demo::PhysicsDebugFlags::iter(&self) -> bitflags::iter::Iter<Self>\n",
        "pub fn acacia_demo::PhysicsDebugFlags::iter_names(&self) -> bitflags::iter::IterNames<Self>\n",
        "impl core::iter::traits::collect::IntoIterator for acacia_demo::PhysicsDebugFlags\n",
        "pub type acacia_demo::PhysicsDebugFlags::IntoIter = bitflags::iter::Iter<Self>\n",
        "pub fn acacia_demo::PhysicsDebugFlags::into_iter(self) -> Self::IntoIter\n",
    );

    let violations = check_closure(&[
        CrateScriptApi {
            package: "acacia-core",
            exported_names: &other_exports,
            foreign_sources: &BTreeMap::new(),
            public_api_text: other_api,
        },
        CrateScriptApi {
            package: "acacia-demo",
            exported_names: &main_exports,
            foreign_sources: &BTreeMap::new(),
            public_api_text: main_api,
        },
    ]);
    assert!(violations.is_empty(), "unexpected violations: {violations:?}");

    let bad_exports = BTreeSet::from(["BadFlags".to_owned()]);
    let bad_api = concat!(
        "pub struct acacia_demo::script::BadFlags\n",
        "impl acacia_demo::BadFlags\n",
        "pub fn acacia_demo::BadFlags::raw_flags(&self) -> bitflags::Flags\n",
        "pub fn acacia_demo::BadFlags::bad_impl<impl core::convert::Into<acacia_demo::internal::Hidden>>",
        "(&self, impl core::convert::Into<acacia_demo::internal::Hidden>)\n",
    );
    let bad_violations = check_closure(&[CrateScriptApi {
        package: "acacia-demo",
        exported_names: &bad_exports,
        foreign_sources: &BTreeMap::new(),
        public_api_text: bad_api,
    }]);
    let messages = bad_violations
        .iter()
        .map(|v| v.message.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(messages.contains("bitflags::Flags"), "got:\n{messages}");
    assert!(messages.contains("acacia_demo::internal::Hidden"), "got:\n{messages}");
    assert_eq!(bad_violations.len(), 2, "got: {bad_violations:?}");
}

#[test]
fn closure_check_flags_non_script_types_across_all_positions() {
    let exports = BTreeSet::from([
        "BadTrait".to_owned(),
        "BadStruct".to_owned(),
        "BadEnum".to_owned(),
        "BadWrapper".to_owned(),
        "BadAlias".to_owned(),
    ]);
    let api = concat!(
        "pub trait acacia_demo::script::BadTrait: acacia_other::engine::ForeignSeal\n",
        "pub fn acacia_demo::BadTrait::run<T: acacia_demo::internal::HiddenBound>(&self, T) ",
        "-> acacia_demo::internal::HiddenRet\n",
        "pub struct acacia_demo::script::BadStruct\n",
        "pub acacia_demo::script::BadStruct::raw: acacia_demo::internal::HiddenField\n",
        "impl acacia_demo::script::BadStruct\n",
        "pub fn acacia_demo::BadStruct::take(&self, acacia_demo::internal::HiddenParam) ",
        "where acacia_demo::internal::HiddenWhere: core::marker::Send\n",
        "pub enum acacia_demo::script::BadEnum\n",
        "pub acacia_demo::script::BadEnum::Wrap(acacia_demo::internal::HiddenVariant)\n",
        "pub struct acacia_demo::script::BadWrapper\n",
        "impl core::ops::deref::Deref for acacia_demo::script::BadWrapper\n",
        "pub type acacia_demo::script::BadWrapper::Target = acacia_demo::internal::HiddenTarget\n",
        "pub fn acacia_demo::script::free_fn() -> acacia_demo::internal::HiddenFree\n",
        "pub const acacia_demo::script::CONST_ITEM: acacia_demo::internal::HiddenConst\n",
        "pub type acacia_demo::script::BadAlias = acacia_other::template::Generic<acacia_demo::internal::HiddenArg>\n",
    );

    let violations = check_closure(&[CrateScriptApi {
        package: "acacia-demo",
        exported_names: &exports,
        foreign_sources: &BTreeMap::new(),
        public_api_text: api,
    }]);
    assert!(violations.iter().all(|v| v.rule == RULE_CLOSURE));
    let messages = violations
        .iter()
        .map(|v| v.message.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    for expected in [
        "acacia_other::engine::ForeignSeal",
        "acacia_demo::internal::HiddenBound",
        "acacia_demo::internal::HiddenRet",
        "acacia_demo::internal::HiddenField",
        "acacia_demo::internal::HiddenParam",
        "acacia_demo::internal::HiddenWhere",
        "acacia_demo::internal::HiddenVariant",
        "acacia_demo::internal::HiddenTarget",
        "acacia_demo::internal::HiddenFree",
        "acacia_demo::internal::HiddenConst",
        "acacia_demo::internal::HiddenArg",
    ] {
        assert!(messages.contains(expected), "missing `{expected}` in:\n{messages}");
    }
}

#[test]
fn closure_check_allows_a_same_crate_seal_only_where_it_is_a_bound() {
    let exports = BTreeSet::from(["Handle".to_owned(), "Reference".to_owned()]);
    let api = concat!(
        "pub struct acacia_demo::script::Handle\n",
        "pub struct acacia_demo::script::Reference\n",
        "impl acacia_demo::script::Reference\n",
        "pub fn acacia_demo::Reference::bounded<T: acacia_demo::engine::SealGeneric>(T)\n",
        "pub fn acacia_demo::Reference::bounded_where<T>(T) where T: acacia_demo::engine::SealWhere\n",
        "pub fn acacia_demo::Reference::bound_argument",
        "<T: core::convert::Into<acacia_demo::engine::SealArgument>>(T)\n",
        "pub fn acacia_demo::Reference::parameter(&self, acacia_demo::engine::SealParameter)\n",
        "pub fn acacia_demo::Reference::bounded_type(&self) ",
        "where acacia_demo::engine::SealBoundedType: core::marker::Send\n",
        "pub fn acacia_demo::Reference::foreign<T: acacia_other::engine::ForeignSeal>(T)\n",
        "impl<T: acacia_demo::engine::SealImpl> core::convert::From<core::option::Option<T>> ",
        "for acacia_demo::script::Reference\n",
        "pub fn acacia_demo::script::Reference::from(core::option::Option<T>) -> Self\n",
        "impl<T> core::convert::From<alloc::vec::Vec<T>> for acacia_demo::script::Reference ",
        "where T: acacia_demo::engine::SealImplWhere\n",
        "impl<T: acacia_demo::internal::HiddenImplBound> core::convert::From<T> for acacia_demo::script::Handle\n",
        "impl<T: acacia_other::engine::ForeignImplSeal> core::convert::From<alloc::boxed::Box<T>> ",
        "for acacia_demo::script::Handle\n",
    );

    let violations = check_closure(&[CrateScriptApi {
        package: "acacia-demo",
        exported_names: &exports,
        foreign_sources: &BTreeMap::new(),
        public_api_text: api,
    }]);
    assert!(violations.iter().all(|v| v.rule == RULE_CLOSURE));
    let flagged: BTreeSet<&str> = violations.iter().filter_map(|v| v.message.split('`').nth(1)).collect();
    assert_eq!(
        flagged,
        BTreeSet::from([
            "acacia_demo::engine::SealArgument",
            "acacia_demo::engine::SealParameter",
            "acacia_demo::engine::SealBoundedType",
            "acacia_other::engine::ForeignSeal",
            "acacia_demo::internal::HiddenImplBound",
            "acacia_other::engine::ForeignImplSeal",
        ]),
        "got: {violations:?}"
    );
    assert_eq!(violations.len(), 6, "got: {violations:?}");
}

#[test]
fn world_pub_fields_flags_components_and_resources_and_allows_value_types() {
    let core_exports = BTreeSet::new();
    let core_api = r#"
pub struct acacia_core_ext::CoreJoint
impl acacia_ecs::component::Component for acacia_core_ext::CoreJoint
"#;
    let exports = BTreeSet::from([
        "Body".to_owned(),
        "Input".to_owned(),
        "SettingsValue".to_owned(),
        "PrivateBody".to_owned(),
        "JointAlias".to_owned(),
    ]);
    let api = r#"
pub struct acacia_demo::script::Body
pub acacia_demo::script::Body::mass: f32
pub acacia_demo::Body::mass: f32
impl acacia_ecs::component::Component for acacia_demo::components::Body
pub struct acacia_demo::script::Input
pub acacia_demo::script::Input::enabled: bool
impl acacia_core::asset_id::Resource for acacia_demo::resources::Input
pub struct acacia_demo::script::SettingsValue
pub acacia_demo::script::SettingsValue::gain: f32
pub struct acacia_demo::script::PrivateBody
impl acacia_ecs::component::Component for acacia_demo::components::PrivateBody
pub type acacia_demo::script::JointAlias = acacia_core_ext::CoreJoint
pub acacia_demo::script::JointAlias::stiffness: f32
"#;

    let violations = check_world_pub_fields(&[
        CrateScriptApi {
            package: "acacia-core-ext",
            exported_names: &core_exports,
            foreign_sources: &BTreeMap::new(),
            public_api_text: core_api,
        },
        CrateScriptApi {
            package: "acacia-demo",
            exported_names: &exports,
            foreign_sources: &BTreeMap::new(),
            public_api_text: api,
        },
    ]);
    assert!(violations.iter().all(|v| v.rule == RULE_WORLD_PUB_FIELDS));
    let subjects: Vec<&str> = violations.iter().map(|v| v.subject.as_str()).collect();
    assert_eq!(subjects, vec!["Body::mass", "Input::enabled", "JointAlias::stiffness"]);
}

#[test]
fn doc_hidden_audit_allows_private_mod_and_flags_script_exports() {
    let exported = BTreeSet::from([
        "PublicItem".to_owned(),
        "HiddenType".to_owned(),
        "HiddenEnum".to_owned(),
        "HiddenTrait".to_owned(),
        "hidden_fn".to_owned(),
    ]);
    let good = r#"
#[doc(hidden)]
pub mod __private {
    #[doc(hidden)]
    pub fn macro_helper() {}
}

#[doc(hidden)]
pub struct InternalOnly;

#[cfg(test)]
mod tests {
    #[doc(hidden)]
    pub fn hidden_fn() {}
}
"#;
    let bad = r#"
#[doc(hidden)]
pub mod script {
    #[doc(hidden)]
    pub use crate::PublicItem;
}

pub struct PublicItem {
    #[doc(hidden)]
    pub secret: u32,
}

impl PublicItem {
    #[doc(alias = "old", hidden)]
    pub fn internal_method(&self) {}
}

#[doc(hidden)]
pub struct HiddenType;

pub enum HiddenEnum {
    #[doc(hidden)]
    HiddenVariant,
}

pub trait HiddenTrait {
    #[doc(hidden)]
    fn hidden_trait_fn(&self);
}

#[doc(hidden)]
pub fn hidden_fn() {}
"#;

    let clean = check_doc_hidden_sources(
        "acacia-demo",
        &exported,
        &[
            ("crates/acacia-demo/src/lib.rs".to_owned(), good.to_owned()),
            (
                "crates/acacia-demo/src/__private.rs".to_owned(),
                "#[doc(hidden)] pub fn hidden_fn() {}".to_owned(),
            ),
        ],
    );
    assert!(clean.is_empty(), "unexpected violations: {clean:?}");

    let found = check_doc_hidden_sources(
        "acacia-demo",
        &exported,
        &[("crates/acacia-demo/src/lib.rs".to_owned(), bad.to_owned())],
    );
    assert!(found.iter().all(|v| v.rule == RULE_DOC_HIDDEN));
    let subjects: BTreeSet<&str> = found.iter().map(|v| v.subject.as_str()).collect();
    for expected in [
        "mod script",
        "pub use in script",
        "PublicItem::secret",
        "PublicItem::internal_method",
        "HiddenType",
        "HiddenEnum::HiddenVariant",
        "HiddenTrait::hidden_trait_fn",
        "hidden_fn",
    ] {
        assert!(subjects.contains(expected), "missing `{expected}` in {subjects:?}");
    }
}
