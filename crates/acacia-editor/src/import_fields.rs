//! Hand-authored inspector field descriptors for editable asset *import settings*
//! sidecars (`.spriteimport` / `.asepriteimport` / `.audioimport`).
//!
//! Sprite/texture and audio assets carry per-asset import settings in a TOML
//! sidecar next to the source file (`hero.png.spriteimport`,
//! `hero.aseprite.asepriteimport`, `music.wav.audioimport`). Like
//! [`crate::material_fields`], each descriptor maps
//! one user-meaningful sidecar key onto an inspector row (label + editor widget
//! kind) so the "Import" section can render and edit it.
//!
//! SOURCE OF TRUTH: the real settings structs in the importer crates. Editor-core
//! depends on those crates, so the round-trip (deserialize, validate,
//! serialize-back) goes through the genuine
//! [`acacia_import_support::sprite_settings::SpriteImportSettings`] and
//! [`acacia_import::audio_importer::AudioImportSettings`] structs rather than a
//! mirrored copy — that is strictly better than the material module's hand-mirror.
//! These descriptors only supply the editor metadata the structs do not carry:
//! the human label, row order, the inspector widget kind, and (for nested sprite
//! sidecars) which TOML table the key lives in.
//!
//! Only the inline-editable scalar/enum top-level fields are exposed. Nested
//! tables (grid/polygon/automatic slicing, manual frames, `[platform.*]`
//! overrides) are deliberately out of scope and stay editable by hand-editing
//! the sidecar.

use acacia_api_desc::FieldType;

/// Which TOML table an import field lives in. Sprite sidecars are nested
/// (`[texture]` / `[sprite]`); audio sidecars are flat (root table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportSection {
    /// The `[texture]` table of a `.spriteimport` sidecar.
    Texture,
    /// The `[sprite]` table of a `.spriteimport` sidecar.
    Sprite,
    /// The root table of a `.audioimport` sidecar.
    AudioRoot,
    /// The root table of an `.asepriteimport` sidecar.
    #[cfg(feature = "editor-package-acacia-import-aseprite")]
    AsepriteRoot,
}

impl ImportSection {
    /// The TOML table name this section reads/writes, or `None` for the root
    /// table (audio).
    pub fn table_key(self) -> Option<&'static str> {
        match self {
            ImportSection::Texture => Some("texture"),
            ImportSection::Sprite => Some("sprite"),
            ImportSection::AudioRoot => None,
            #[cfg(feature = "editor-package-acacia-import-aseprite")]
            ImportSection::AsepriteRoot => None,
        }
    }
}

/// Which sidecar kind an asset's source extension maps to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportKind {
    /// `.spriteimport` sidecar next to an image source.
    Sprite,
    /// `.audioimport` sidecar next to an audio source.
    Audio,
    /// `.asepriteimport` sidecar next to a native Aseprite source.
    #[cfg(feature = "editor-package-acacia-import-aseprite")]
    Aseprite,
}

impl ImportKind {
    /// The sidecar file extension (without leading dot) this kind writes.
    pub fn sidecar_extension(self) -> &'static str {
        match self {
            ImportKind::Sprite => "spriteimport",
            ImportKind::Audio => "audioimport",
            #[cfg(feature = "editor-package-acacia-import-aseprite")]
            ImportKind::Aseprite => "asepriteimport",
        }
    }
}

/// One editable import-settings field: the sidecar table + key it reads/writes
/// (the key doubles as the inspector row's `field_key`), the human label, and
/// the value type driving the editor widget and value parsing/validation.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportFieldDescriptor {
    /// The TOML table the key lives in.
    pub section: ImportSection,
    /// The sidecar key. Doubles as the inspector row's `field_key`, so the write
    /// path recovers the key verbatim (no section prefix, matching Material).
    pub key: &'static str,
    /// Inspector row label.
    pub label: &'static str,
    /// The field's value type (parsing + widget kind).
    pub ty: FieldType,
}

impl ImportFieldDescriptor {
    const fn new(
        section: ImportSection,
        key: &'static str,
        label: &'static str,
        ty: FieldType,
    ) -> Self {
        Self {
            section,
            key,
            label,
            ty,
        }
    }
}

/// Build an enum `FieldType` from the serde-serialized variant tokens. The
/// tokens must match the wire form the `acacia-import` enums deserialize from
/// (`rename_all` snake_case / lowercase), so an edited value round-trips through
/// the real struct.
fn enum_ty(variants: &[&str]) -> FieldType {
    FieldType::Enum {
        variants: variants.iter().map(|v| (*v).to_string()).collect(),
    }
}

/// Editable fields of a `.spriteimport` sidecar.
///
/// Mirrors the top-level `[texture]` and `[sprite]` scalar/enum fields of
/// [`acacia_import_support::sprite_settings::TextureSettings`] and
/// [`acacia_import_support::sprite_settings::SpriteSettings`]. The enum
/// variant tokens match each sidecar enum's serde representation exactly.
pub fn sprite_import_fields() -> Vec<ImportFieldDescriptor> {
    use ImportSection::{Sprite, Texture};
    vec![
        ImportFieldDescriptor::new(Texture, "filter", "Filter", enum_ty(&["nearest", "linear"])),
        ImportFieldDescriptor::new(
            Texture,
            "wrap",
            "Wrap",
            enum_ty(&["clamp", "repeat", "mirror"]),
        ),
        ImportFieldDescriptor::new(Texture, "generate_mips", "Generate Mips", FieldType::Bool),
        ImportFieldDescriptor::new(Texture, "max_size", "Max Size", FieldType::U32),
        ImportFieldDescriptor::new(
            Texture,
            "compression",
            "Compression",
            enum_ty(&["none", "auto", "bc7", "astc4x4", "etc2"]),
        ),
        ImportFieldDescriptor::new(
            Texture,
            "color_space",
            "Color Space",
            enum_ty(&["srgb", "linear"]),
        ),
        ImportFieldDescriptor::new(Texture, "premultiply", "Premultiply", FieldType::Bool),
        ImportFieldDescriptor::new(Texture, "normal_map", "Normal Map", FieldType::Bool),
        ImportFieldDescriptor::new(
            Texture,
            "sibling_normal",
            "Sibling Normal",
            FieldType::String,
        ),
        ImportFieldDescriptor::new(Sprite, "pixels_per_unit", "Pixels Per Unit", FieldType::F32),
        ImportFieldDescriptor::new(Sprite, "pivot", "Pivot", FieldType::Vec2),
        ImportFieldDescriptor::new(Sprite, "border", "Border", FieldType::Vec4),
        ImportFieldDescriptor::new(
            Sprite,
            "mode",
            "Mode",
            enum_ty(&["single", "grid", "manual", "polygon", "automatic"]),
        ),
    ]
}

/// Editable fields of a `.audioimport` sidecar.
///
/// Mirrors [`acacia_import::audio_importer::AudioImportSettings`]. The enum
/// variant tokens match `AudioImportLoadType`'s serde representation.
pub fn audio_import_fields() -> Vec<ImportFieldDescriptor> {
    vec![
        ImportFieldDescriptor::new(
            ImportSection::AudioRoot,
            "load_type",
            "Load Type",
            enum_ty(&["buffer", "streaming"]),
        ),
        ImportFieldDescriptor::new(
            ImportSection::AudioRoot,
            "streaming_threshold_seconds",
            "Streaming Threshold (s)",
            FieldType::F64,
        ),
    ]
}

/// Editable fields of the strict root-level `.asepriteimport` schema.
#[cfg(feature = "editor-package-acacia-import-aseprite")]
pub fn aseprite_import_fields() -> Vec<ImportFieldDescriptor> {
    use ImportSection::AsepriteRoot;
    vec![
        ImportFieldDescriptor::new(
            AsepriteRoot,
            "pixels_per_unit",
            "Pixels Per Unit",
            FieldType::F32,
        ),
        ImportFieldDescriptor::new(
            AsepriteRoot,
            "atlas_padding",
            "Atlas Padding",
            FieldType::U32,
        ),
        ImportFieldDescriptor::new(
            AsepriteRoot,
            "filter",
            "Filter",
            enum_ty(&["nearest", "linear"]),
        ),
        ImportFieldDescriptor::new(
            AsepriteRoot,
            "wrap",
            "Wrap",
            enum_ty(&["clamp", "repeat", "mirror"]),
        ),
    ]
}

/// The import kind and editable field descriptors for an asset whose source has
/// extension `ext` (lower-cased, no leading dot), or `None` if the extension has
/// no editable import sidecar.
pub fn import_fields_for_extension(ext: &str) -> Option<(ImportKind, Vec<ImportFieldDescriptor>)> {
    match import_kind_for_extension(ext)? {
        ImportKind::Sprite => Some((ImportKind::Sprite, sprite_import_fields())),
        ImportKind::Audio => Some((ImportKind::Audio, audio_import_fields())),
        #[cfg(feature = "editor-package-acacia-import-aseprite")]
        ImportKind::Aseprite => Some((ImportKind::Aseprite, aseprite_import_fields())),
    }
}

/// The import sidecar kind for a source extension (lower-cased, no leading dot),
/// or `None` if the extension has no editable import sidecar.
///
/// Image extensions mirror `acacia_import::image_importer::ImageImporter`'s
/// `extensions()`; audio extensions mirror
/// `acacia_import::audio_importer::AudioImporter`'s.
pub fn import_kind_for_extension(ext: &str) -> Option<ImportKind> {
    match ext {
        "png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr" | "webp" | "gif" | "tif"
        | "tiff" => Some(ImportKind::Sprite),
        "wav" | "ogg" => Some(ImportKind::Audio),
        #[cfg(feature = "editor-package-acacia-import-aseprite")]
        "ase" | "aseprite" => Some(ImportKind::Aseprite),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprite_descriptor_keys_and_sections_match_loader() {
        let fields = sprite_import_fields();
        let by_key = |key: &str| fields.iter().find(|f| f.key == key).unwrap();
        // Texture-table fields land in `[texture]`.
        assert_eq!(by_key("filter").section, ImportSection::Texture);
        assert_eq!(by_key("max_size").section, ImportSection::Texture);
        assert_eq!(by_key("max_size").ty, FieldType::U32);
        // Sprite-table fields land in `[sprite]`.
        assert_eq!(by_key("pivot").section, ImportSection::Sprite);
        assert_eq!(by_key("pivot").ty, FieldType::Vec2);
        assert_eq!(by_key("border").ty, FieldType::Vec4);
        // Enum tokens are the serde wire form.
        assert_eq!(
            by_key("compression").ty,
            enum_ty(&["none", "auto", "bc7", "astc4x4", "etc2"])
        );
    }

    #[test]
    fn audio_descriptor_keys_match_loader() {
        let fields = audio_import_fields();
        assert_eq!(fields.len(), 2);
        assert!(fields.iter().all(|f| f.section == ImportSection::AudioRoot));
        assert_eq!(fields[0].key, "load_type");
        assert_eq!(fields[0].ty, enum_ty(&["buffer", "streaming"]));
        assert_eq!(fields[1].key, "streaming_threshold_seconds");
        assert_eq!(fields[1].ty, FieldType::F64);
    }

    #[test]
    fn extension_maps_to_import_kind() {
        assert_eq!(import_kind_for_extension("png"), Some(ImportKind::Sprite));
        assert_eq!(import_kind_for_extension("jpeg"), Some(ImportKind::Sprite));
        assert_eq!(import_kind_for_extension("wav"), Some(ImportKind::Audio));
        assert_eq!(import_kind_for_extension("ogg"), Some(ImportKind::Audio));
        assert_eq!(import_kind_for_extension("acaciadata"), None);
        assert_eq!(import_kind_for_extension("node_asset"), None);
        assert_eq!(ImportKind::Sprite.sidecar_extension(), "spriteimport");
        assert_eq!(ImportKind::Audio.sidecar_extension(), "audioimport");
    }

    #[test]
    fn section_table_keys() {
        assert_eq!(ImportSection::Texture.table_key(), Some("texture"));
        assert_eq!(ImportSection::Sprite.table_key(), Some("sprite"));
        assert_eq!(ImportSection::AudioRoot.table_key(), None);
    }

    #[cfg(feature = "editor-package-acacia-import-aseprite")]
    #[test]
    fn aseprite_extensions_use_only_the_aseprite_sidecar_schema() {
        assert_eq!(ImportKind::Aseprite.sidecar_extension(), "asepriteimport");
        assert_eq!(ImportSection::AsepriteRoot.table_key(), None);
        for extension in ["ase", "aseprite"] {
            assert_eq!(
                import_kind_for_extension(extension),
                Some(ImportKind::Aseprite)
            );
        }
        let fields = aseprite_import_fields();
        assert_eq!(
            fields.iter().map(|field| field.key).collect::<Vec<_>>(),
            vec!["pixels_per_unit", "atlas_padding", "filter", "wrap"]
        );
        assert!(fields
            .iter()
            .all(|field| field.section == ImportSection::AsepriteRoot));
    }
}
