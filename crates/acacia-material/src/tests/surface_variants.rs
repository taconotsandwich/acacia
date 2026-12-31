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
