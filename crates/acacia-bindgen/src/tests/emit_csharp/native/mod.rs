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
    let [(path, content)] = files.as_slice() else {
        panic!("expected only the engine namespace, got {files:?}");
    };
    assert_eq!(path, "FfiTypes.g.cs");

    assert!(!content.contains("struct Color"));
    assert!(content.contains(
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING\n\
         using Acacia.Engine.Mathematics;\n\
         #endif\n"
    ));
    assert!(content.contains("    public Color Color;\n"));
}

#[test]
fn manually_defined_mathematics_bvecs_are_not_redeclared_and_import_their_namespace() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "BVec2"
            kind = "struct"
            namespace = "Acacia.Engine.Mathematics"
            fields = [
                { name = "x", type = "u8" },
                { name = "y", type = "u8" },
            ]

            [[types]]
            name = "BVec3"
            kind = "struct"
            namespace = "Acacia.Engine.Mathematics"
            fields = [
                { name = "x", type = "u8" },
                { name = "y", type = "u8" },
                { name = "z", type = "u8" },
            ]

            [[types]]
            name = "Rigidbody2D"
            csharp_name = "FfiRigidbody2D"
            kind = "struct"
            fields = [{ name = "freeze_position", type = "BVec2" }]

            [[types]]
            name = "Rigidbody3D"
            csharp_name = "FfiRigidbody3D"
            kind = "struct"
            fields = [{ name = "freeze_position", type = "BVec3" }]
        "#,
    )
    .unwrap();

    let files = emit_csharp_ffi_types(&model);
    let [(path, content)] = files.as_slice() else {
        panic!("expected only the engine namespace, got {files:?}");
    };
    assert_eq!(path, "FfiTypes.g.cs");

    assert!(!content.contains("struct BVec2"));
    assert!(!content.contains("struct BVec3"));
    assert!(content.contains(concat!(
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED",
        " || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D",
        " || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D\n",
        "using Acacia.Engine.Mathematics;\n",
        "#endif\n",
    )));
    assert!(content.contains("    public BVec2 FreezePosition;\n"));
    assert!(content.contains("    public BVec3 FreezePosition;\n"));
}

#[test]
fn target_library_entry_point_and_nuint_are_emitted() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "usize"
            kind = "primitive"

            [[types]]
            name = "i32"
            kind = "primitive"

            [[types]]
            name = "u32"
            kind = "primitive"

            [[functions]]
            name = "acacia_net_get_last_error"
            entry_point = "acacia_error_get_last"
            library = "acacia_net_world"
            targets = "all"
            package = "acacia-networking"
            returns = "i32"
            params = [{ name = "len", type = "usize" }]

            [[functions]]
            name = "acacia_http_server_stop"
            library = "acacia_http_server"
            targets = "native"
            package = "acacia-http-server"
            returns = "u32"

            [[functions]]
            name = "acacia_native_only_helper"
            targets = "native"
            returns = "u32"

            [[functions]]
            name = "acacia_web_only_helper"
            library = "acacia_web_bridge"
            targets = "browser"
            returns = "u32"
        "#,
    )
    .unwrap();

    let files = emit_csharp_native_methods(&model);
    let (_, content) = &files[0];

    assert!(content.contains("[LibraryImport(WorldNetLibName, EntryPoint = \"acacia_error_get_last\")]"));
    assert!(content.contains("internal static int acacia_net_get_last_error(nuint len)"));
    assert!(!content.contains(concat!(
        "#if !ACACIA_BROWSER\n",
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER",
    )));
    assert!(content.contains(concat!(
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER\n",
        "    [LibraryImport(HttpServerLibName, EntryPoint = \"acacia_http_server_stop\")]",
    )));
    assert!(content.contains(concat!(
        "#if !ACACIA_BROWSER\n",
        "    [LibraryImport(BindgenLibName, EntryPoint = \"acacia_native_only_helper\")]",
    )));
    assert!(content.contains(
        "#if ACACIA_BROWSER\n    [LibraryImport(\"acacia_web_bridge\", EntryPoint = \"acacia_web_only_helper\")]"
    ));
}

#[test]
fn ffi_types_are_emitted_one_file_per_declared_namespace() {
    let model = ApiModel::load_str(
        r#"
            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "VideoFit"
            namespace = "Acacia.Engine.Video"
            kind = "enum"
            repr = "u8"
            public = true
            variants = ["Contain", "Cover"]

            [[types]]
            name = "VideoSnapshot"
            csharp_name = "FfiVideoSnapshot"
            kind = "struct"
            fields = [{ name = "fit", type = "VideoFit" }]

            [[types]]
            name = "VideoOverlay"
            namespace = "Acacia.Engine.Video"
            csharp_name = "FfiVideoOverlay"
            kind = "struct"
            fields = [{ name = "snapshot", type = "VideoSnapshot" }]
        "#,
    )
    .unwrap();

    let files = emit_csharp_ffi_types(&model);
    let paths: Vec<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(paths, ["FfiTypes.g.cs", "Video/FfiTypes.g.cs"]);

    let root = &files[0].1;
    assert!(root.contains("namespace Acacia.Engine;\n"));
    assert!(root.contains("using Acacia.Engine.Video;\n"));
    assert!(root.contains("internal struct FfiVideoSnapshot\n"));
    assert!(root.contains("    public VideoFit Fit;\n"));
    assert!(!root.contains("enum VideoFit"));

    let video = &files[1].1;
    assert!(video.contains("namespace Acacia.Engine.Video;\n"));
    assert!(video.contains("public enum VideoFit : byte\n"));
    assert!(video.contains("internal struct FfiVideoOverlay\n"));
    assert!(!video.contains("using Acacia.Engine.Video;"));
}
