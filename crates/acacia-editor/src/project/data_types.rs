/// The `type` header value that marks an `.acaciadata` file as a timeline.
///
/// A timeline is a typed data asset (`.acaciadata`) whose `type` header is
/// `TimelineAsset`, the simple name of the managed data class the runtime loads
/// it into. The importer copies this header into the registry `type_name`, so a
/// built timeline reports kind `TimelineAsset` with no extra inference. Its
/// document is not field-shaped (the runtime builds it through
/// `TimelineTomlLoader`), so the generic data inspector yields to the bespoke
/// timeline path for it.
pub(super) const TIMELINE_DATA_TYPE: &str = "TimelineAsset";
pub(super) const SPRITE_ANIMATION_CLIP_DATA_TYPE: &str = "acacia.animation2d.spriteanimationclip";
pub(super) const ANIMATION_CLIP_3D_DATA_TYPE: &str = "acacia.animation3d.animationclip3d";

/// Whether an `.acaciadata` `type` header names the engine timeline type.
pub(super) fn is_timeline_type(type_header: &str) -> bool {
    type_header == TIMELINE_DATA_TYPE
}

/// The display name of the engine package whose own editor authors the data
/// type `type_header`, one of that package's types (`acacia.<package>.<type>`),
/// such as Audio for `acacia.audio.audioevent`. The package editor checks the
/// whole document before it saves, which field-by-field Inspector edits
/// cannot, so the generic data inspector leaves such a type to it.
pub(super) fn package_editor_of_data_type(type_header: &str) -> Option<&'static str> {
    let (package, _) = type_header.strip_prefix("acacia.")?.split_once('.')?;
    acacia_engine_packages::package_spec(&format!("acacia-{package}"))
        .filter(|spec| !spec.editor_crates.is_empty())
        .map(|spec| spec.display_name)
}

pub(super) fn is_animation_clip_data_type(type_header: &str) -> bool {
    matches!(
        type_header,
        SPRITE_ANIMATION_CLIP_DATA_TYPE | ANIMATION_CLIP_3D_DATA_TYPE
    )
}
