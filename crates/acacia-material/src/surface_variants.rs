//! The variants of the PBR and unlit surface passes, shared by baking and by
//! runtime package selection.

use std::collections::BTreeSet;

/// The engine pass family a surface shader is composed with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceShaderKind {
    Pbr,
    Unlit,
}

pub const PBR_DEFINE_SETS: &[&[&str]] = &[
    &[],
    &["LOD_CROSSFADE"],
    &["HAS_SHADOWS"],
    &["HAS_SHADOWS", "LOD_CROSSFADE"],
    &["ALPHA_TO_COVERAGE"],
    &["ALPHA_TO_COVERAGE", "LOD_CROSSFADE"],
    &["ALPHA_TO_COVERAGE", "HAS_SHADOWS"],
    &["ALPHA_TO_COVERAGE", "HAS_SHADOWS", "LOD_CROSSFADE"],
    &["HAS_SSR"],
    &["HAS_SSR", "LOD_CROSSFADE"],
    &["HAS_SSR", "HAS_SHADOWS"],
    &["HAS_SSR", "HAS_SHADOWS", "LOD_CROSSFADE"],
    &["HAS_SSR", "ALPHA_TO_COVERAGE"],
    &["HAS_SSR", "ALPHA_TO_COVERAGE", "LOD_CROSSFADE"],
    &["HAS_SSR", "ALPHA_TO_COVERAGE", "HAS_SHADOWS"],
    &["HAS_SSR", "ALPHA_TO_COVERAGE", "HAS_SHADOWS", "LOD_CROSSFADE"],
    &["HAS_COOKIES"],
    &["HAS_COOKIES", "LOD_CROSSFADE"],
    &["HAS_COOKIES", "HAS_SHADOWS"],
    &["HAS_COOKIES", "HAS_SHADOWS", "LOD_CROSSFADE"],
    &["HAS_COOKIES", "ALPHA_TO_COVERAGE"],
    &["HAS_COOKIES", "ALPHA_TO_COVERAGE", "LOD_CROSSFADE"],
    &["HAS_COOKIES", "ALPHA_TO_COVERAGE", "HAS_SHADOWS"],
    &["HAS_COOKIES", "ALPHA_TO_COVERAGE", "HAS_SHADOWS", "LOD_CROSSFADE"],
    &["HAS_COOKIES", "HAS_SSR"],
    &["HAS_COOKIES", "HAS_SSR", "LOD_CROSSFADE"],
    &["HAS_COOKIES", "HAS_SSR", "HAS_SHADOWS"],
    &["HAS_COOKIES", "HAS_SSR", "HAS_SHADOWS", "LOD_CROSSFADE"],
    &["HAS_COOKIES", "HAS_SSR", "ALPHA_TO_COVERAGE"],
    &["HAS_COOKIES", "HAS_SSR", "ALPHA_TO_COVERAGE", "LOD_CROSSFADE"],
    &["HAS_COOKIES", "HAS_SSR", "ALPHA_TO_COVERAGE", "HAS_SHADOWS"],
    &[
        "HAS_COOKIES",
        "HAS_SSR",
        "ALPHA_TO_COVERAGE",
        "HAS_SHADOWS",
        "LOD_CROSSFADE",
    ],
];
/// The unlit variants of a project surface shader. Its textures are bound per
/// material, so it has no bindless variant.
pub const AUTHORED_UNLIT_DEFINE_SETS: &[&[&str]; 2] = &[&[], &["GPU_DRIVEN_INSTANCING"]];
pub const UNLIT_BINDLESS_DEFINE_SET: &[&str] = &["GPU_DRIVEN_INSTANCING", "BINDLESS"];
pub const UNLIT_DEFINE_SETS: &[&[&str]] = &[
    AUTHORED_UNLIT_DEFINE_SETS[0],
    AUTHORED_UNLIT_DEFINE_SETS[1],
    UNLIT_BINDLESS_DEFINE_SET,
];

impl SurfaceShaderKind {
    /// The family a material shader declares, or `None` for explicit passes.
    pub fn declared(render: &acacia_render::material::MaterialShaderRenderDescriptor) -> Option<Self> {
        use acacia_render::material::MaterialShaderRenderDescriptor;
        match render {
            MaterialShaderRenderDescriptor::Passes { .. } => None,
            MaterialShaderRenderDescriptor::Pbr { .. } => Some(Self::Pbr),
            MaterialShaderRenderDescriptor::Unlit => Some(Self::Unlit),
        }
    }

    /// Every variant a project surface shader is baked with, the plain one first.
    pub fn define_sets(self) -> &'static [&'static [&'static str]] {
        match self {
            Self::Pbr => PBR_DEFINE_SETS,
            Self::Unlit => AUTHORED_UNLIT_DEFINE_SETS,
        }
    }

    /// Whether a surface shader is baked with exactly `defines`.
    /// `builtin_bindless` admits the variant only the built-in unlit shader has.
    pub fn supports(self, defines: &BTreeSet<String>, builtin_bindless: bool) -> bool {
        let sets = if self == Self::Unlit && builtin_bindless {
            UNLIT_DEFINE_SETS
        } else {
            self.define_sets()
        };
        sets.iter()
            .any(|set| set.len() == defines.len() && set.iter().all(|define| defines.contains(*define)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_variant_contract_excludes_unsupported_combinations() {
        let flags = [
            "LOD_CROSSFADE",
            "ALPHA_TO_COVERAGE",
            "HAS_SHADOWS",
            "HAS_SSR",
            "HAS_COOKIES",
        ];
        assert_eq!(PBR_DEFINE_SETS.len(), 32);
        for mask in 0..32 {
            let defines = flags
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .map(|(_, name)| (*name).into())
                .collect();
            assert!(SurfaceShaderKind::Pbr.supports(&defines, false), "{defines:?}");
        }
        assert!(!SurfaceShaderKind::Pbr.supports(&BTreeSet::from(["GPU_DRIVEN_INSTANCING".into()]), false));
        assert_eq!(SurfaceShaderKind::Unlit.define_sets().len(), 2);
        assert!(!SurfaceShaderKind::Unlit.supports(&BTreeSet::from(["HAS_SHADOWS".into()]), true));
        let bindless = BTreeSet::from(["GPU_DRIVEN_INSTANCING".into(), "BINDLESS".into()]);
        assert!(!SurfaceShaderKind::Unlit.supports(&bindless, false));
        assert!(SurfaceShaderKind::Unlit.supports(&bindless, true));
    }
}
