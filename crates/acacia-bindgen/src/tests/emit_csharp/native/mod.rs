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
            name = "PlaybackHandle"
            namespace = "Acacia.Engine.Animation3D"
            kind = "struct"
            csharp_name = "FfiPlaybackHandle"
            fields = [{ name = "id", type = "u64" }]

            [[functions]]
            name = "acacia_animator3d_stop_playback"
            package = "acacia-animation3d"
            params = [{ name = "handle", type = "PlaybackHandle" }]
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

#[test]
fn function_pointer_param_is_a_typed_unmanaged_pointer_in_an_unsafe_method() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "u64"
            kind = "primitive"

            [[types]]
            name = "i32"
            kind = "primitive"

            [[functions]]
            name = "acacia_listen"
            returns = "u64"
            params = [
                { name = "mode", type = "u8" },
                { name = "callback", type = "fn(u64, i32) -> u8" },
            ]

            [[functions]]
            name = "acacia_stop"
            returns = "u8"
            params = [{ name = "context", type = "u64" }]
        "#,
    )
    .unwrap();

    let files = emit_csharp_native_methods(&model);
    let (_, content) = &files[0];

    let pointer = "delegate* unmanaged[Cdecl]<ulong, int, byte> callback";
    assert!(
        content.contains(&format!(
            "    private static unsafe partial ulong acacia_listen_native(byte mode, {pointer});\n"
        )),
        "{content}"
    );
    assert!(
        content.contains(&format!(
            "    internal static unsafe ulong acacia_listen(byte mode, {pointer})\n"
        )),
        "{content}"
    );
    assert!(content.contains("    private static partial byte acacia_stop_native(ulong context);\n"));
    assert!(content.contains("    internal static byte acacia_stop(ulong context)\n"));
}

#[test]
fn manually_defined_mathematics_color_is_not_redeclared_and_imports_its_namespace() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "f32"
            kind = "primitive"

            [[types]]
            name = "Color"
            kind = "struct"
            namespace = "Acacia.Engine.Mathematics"
            fields = [
                { name = "r", type = "f32" },
                { name = "g", type = "f32" },
                { name = "b", type = "f32" },
                { name = "a", type = "f32" },
            ]

            [[types]]
            name = "FfiTextRenderer"
            kind = "struct"
            fields = [
                { name = "color", type = "Color" },
            ]
        "#,
    )
    .unwrap();

    let files = emit_csharp_ffi_types(&model);
    let (_, content) = &files[0];

    assert!(!content.contains("struct Color"));
    assert!(content.contains(
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI\n\
         using Acacia.Engine.Mathematics;\n\
         #endif\n"
    ));
    assert!(content.contains("    public Color Color;\n"));
}
