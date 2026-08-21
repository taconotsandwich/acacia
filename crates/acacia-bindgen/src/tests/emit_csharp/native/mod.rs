use super::*;

#[test]
fn cross_namespace_using_is_guarded_by_the_requesting_function_package() {
    let model = ApiModel::load_str(
        r#"
            namespace = "Acacia.Engine"

            [[types]]
            name = "u64"
            kind = "primitive"

            [[types]]
            name = "MontageHandle"
            namespace = "Acacia.Engine.Animation3D"
            kind = "struct"
            csharp_name = "FfiMontageHandle"
            fields = [{ name = "id", type = "u64" }]

            [[functions]]
            name = "acacia_animator3d_stop_montage"
            package = "acacia-animation3d"
            params = [{ name = "handle", type = "MontageHandle" }]
        "#,
    )
    .unwrap();

    let files = emit_csharp_native_methods(&model);
    let (_, content) = &files[0];

    assert!(content.contains(
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION3D\n\
         using Acacia.Engine.Animation3D;\n\
         #endif\n"
    ));
}
