use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{
    count_runtime_marshalling_declarations, scan_blittable_types, validate_import_marshalling,
    validate_runtime_marshalling_disabled,
};
use crate::managed_abi_contract::managed_imports::{AbiSignature, AbiType, parse_managed_imports};

const CDECL: &str = "[UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]";

fn declared_types() -> BTreeSet<String> {
    let mut types = BTreeSet::new();
    scan_blittable_types(
        "[StructLayout(LayoutKind.Sequential)]\n\
         internal struct Entity\n{\n    public ulong Bits;\n}\n\
         internal enum StatusCode : int\n{\n    Ok = 0,\n}\n\
         internal struct LooseLayout\n{\n    public ulong Bits;\n}\n\
         internal enum LooseWidth\n{\n    Ok = 0,\n}\n",
        &mut types,
    );
    types
}

fn marshalling_errors(source: &str) -> Vec<String> {
    let mut imports = Vec::new();
    parse_managed_imports(Path::new("fixture.cs"), source, &mut imports)
        .expect("parse marshalling fixture");
    validate_import_marshalling(Path::new(""), &imports, &declared_types())
}

fn engine_fixture(sources: &[(&str, &str)]) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "acacia-managed-abi-contract-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    for (relative, source) in sources {
        let path = root.join("dotnet/Acacia/Engine").join(relative);
        std::fs::create_dir_all(path.parent().expect("fixture path has a parent"))
            .expect("create fixture directory");
        std::fs::write(&path, source).expect("write fixture source");
    }
    root
}

#[test]
fn runtime_marshalling_validator_requires_exactly_one_engine_declaration() {
    assert_eq!(
        count_runtime_marshalling_declarations(
            "using System.Runtime.CompilerServices;\n\
             [assembly: DisableRuntimeMarshalling]\n\
             [assembly: System.Runtime.CompilerServices.DisableRuntimeMarshallingAttribute]\n"
        ),
        2
    );
    assert_eq!(
        count_runtime_marshalling_declarations(
            "// [assembly: DisableRuntimeMarshalling]\n\
             [assembly: InternalsVisibleTo(\"Acacia.Engine.Tests\")]\n\
             [module: DisableRuntimeMarshalling]\n"
        ),
        0
    );

    let declared =
        engine_fixture(&[("AssemblyInfo.cs", "[assembly: DisableRuntimeMarshalling]\n")]);
    assert!(validate_runtime_marshalling_disabled(&declared).is_empty());

    let missing = engine_fixture(&[("Acacia.cs", "internal sealed class Acacia { }\n")]);
    let errors = validate_runtime_marshalling_disabled(&missing);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("must declare [assembly: DisableRuntimeMarshalling]")),
        "{errors:#?}"
    );

    let duplicated = engine_fixture(&[
        ("AssemblyInfo.cs", "[assembly: DisableRuntimeMarshalling]\n"),
        ("Acacia.cs", "[assembly: DisableRuntimeMarshalling]\n"),
    ]);
    let errors = validate_runtime_marshalling_disabled(&duplicated);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("declares DisableRuntimeMarshalling 2 times")),
        "{errors:#?}"
    );

    let uncompiled = engine_fixture(&[(
        "Tests/AssemblyInfo.cs",
        "[assembly: DisableRuntimeMarshalling]\n",
    )]);
    let errors = validate_runtime_marshalling_disabled(&uncompiled);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("outside the compiled engine assembly")),
        "{errors:#?}"
    );

    let absent = engine_fixture(&[]);
    let errors = validate_runtime_marshalling_disabled(&absent);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("read dotnet/Acacia/Engine sources")),
        "{errors:#?}"
    );
}

#[test]
fn marshalling_validator_requires_utf8_strings_and_one_byte_bools() {
    assert_eq!(
        declared_types(),
        BTreeSet::from(["Entity".to_owned(), "StatusCode".to_owned()])
    );

    let accepted = format!(
        "[LibraryImport(\"acacia_ffi\", StringMarshalling = StringMarshalling.Utf8)]\n{CDECL}\n\
         internal static partial int acacia_set_name(string name, int overwrite);\n\
         [LibraryImport(\"acacia_ffi\")]\n{CDECL}\n\
         [return: MarshalAs(UnmanagedType.U1)]\n\
         internal static partial bool acacia_get_flag([MarshalAs(UnmanagedType.I1)] bool flag);\n\
         [LibraryImport(\"acacia_ffi\")]\n{CDECL}\n\
         internal static partial StatusCode acacia_read(Entity entity, out ulong value);\n"
    );
    assert!(marshalling_errors(&accepted).is_empty(), "{accepted}");

    let rejected = [
        (
            format!(
                "[LibraryImport(\"acacia_ffi\")]\n{CDECL}\n\
                 internal static partial int acacia_set_name(string name);\n"
            ),
            "passes a string parameter without StringMarshalling.Utf8",
        ),
        (
            format!(
                "[LibraryImport(\"acacia_ffi\", StringMarshalling = StringMarshalling.Utf16)]\n{CDECL}\n\
                 internal static partial int acacia_set_name(string name);\n"
            ),
            "declares unmodelled StringMarshalling StringMarshalling.Utf16",
        ),
        (
            format!(
                "[LibraryImport(\"acacia_ffi\", StringMarshalling = StringMarshalling.Utf8)]\n{CDECL}\n\
                 internal static partial int acacia_set_name(int overwrite);\n"
            ),
            "declares StringMarshalling without a string parameter or return",
        ),
        (
            format!(
                "[LibraryImport(\"acacia_ffi\")]\n{CDECL}\n\
                 internal static partial int acacia_get_flag(bool flag);\n"
            ),
            "passes a bool parameter without explicit one-byte marshalling",
        ),
        (
            format!(
                "[LibraryImport(\"acacia_ffi\")]\n{CDECL}\n\
                 internal static partial int acacia_get_flag([MarshalAs(UnmanagedType.Bool)] bool flag);\n"
            ),
            "marshals a bool parameter as UnmanagedType.Bool instead of one byte",
        ),
        (
            format!(
                "[LibraryImport(\"acacia_ffi\")]\n{CDECL}\n\
                 [return: MarshalAs(UnmanagedType.Bool)]\n\
                 internal static partial bool acacia_get_flag();\n"
            ),
            "marshals a bool return as UnmanagedType.Bool instead of one byte",
        ),
    ];
    for (source, expected) in rejected {
        let errors = marshalling_errors(&source);
        assert!(
            errors.iter().any(|error| error.contains(expected)),
            "expected `{expected}` for `{source}`, found {errors:#?}"
        );
    }
}

#[test]
fn marshalling_validator_fails_closed_on_unmodelled_constructs() {
    let rejected = [
        (
            format!(
                "[LibraryImport(\"acacia_ffi\")]\n{CDECL}\n\
                 internal static partial int acacia_read(LooseLayout value);\n"
            ),
            "crosses the boundary with non-blittable LooseLayout parameter",
        ),
        (
            format!(
                "[LibraryImport(\"acacia_ffi\")]\n{CDECL}\n\
                 internal static partial LooseWidth acacia_read();\n"
            ),
            "crosses the boundary with non-blittable LooseWidth return",
        ),
        (
            format!(
                "[LibraryImport(\"acacia_ffi\")]\n{CDECL}\n\
                 internal static partial int acacia_read(char value);\n"
            ),
            "crosses the boundary with non-blittable char parameter",
        ),
        (
            format!(
                "[LibraryImport(\"acacia_ffi\")]\n{CDECL}\n\
                 internal static partial int acacia_read([MarshalAs(UnmanagedType.U4)] uint value);\n"
            ),
            "declares unmodelled MarshalAs(UnmanagedType.U4) on a uint parameter",
        ),
    ];
    for (source, expected) in rejected {
        let errors = marshalling_errors(&source);
        assert!(
            errors.iter().any(|error| error.contains(expected)),
            "expected `{expected}` for `{source}`, found {errors:#?}"
        );
    }

    let unparsed = [
        (
            format!(
                "[LibraryImport(\"acacia_ffi\", SetLastError = true)]\n{CDECL}\n\
                 internal static partial int acacia_read();\n"
            ),
            "LibraryImport declares unmodelled option `SetLastError`",
        ),
        (
            "[DllImport(\"acacia_ffi\", StringMarshalling = StringMarshalling.Utf8)]\n\
             internal static extern int acacia_read(string name);\n"
                .to_owned(),
            "DllImport declares unmodelled option `StringMarshalling`",
        ),
        (
            format!(
                "[LibraryImport(\"acacia_ffi\")]\n{CDECL}\n\
                 internal static partial int acacia_read([MarshalUsing(typeof(Custom))] string name);\n"
            ),
            "unmodelled parameter attribute `[MarshalUsing(typeof(Custom))]`",
        ),
        (
            format!(
                "[LibraryImport(\"acacia_ffi\")]\n{CDECL}\n\
                 [param: MarshalAs(UnmanagedType.U1)]\n\
                 internal static partial int acacia_read();\n"
            ),
            "unmodelled marshalling attribute `[param: MarshalAs(UnmanagedType.U1)]`",
        ),
    ];
    for (source, expected) in unparsed {
        let error = parse_managed_imports(Path::new("fixture.cs"), &source, &mut Vec::new())
            .expect_err("unmodelled marshalling construct must fail closed");
        assert!(
            error.contains(expected),
            "expected `{expected}`, got {error}"
        );
    }
}

#[test]
fn marshalling_validator_reads_function_pointer_parameters() {
    let declaration = |pointer: &str| {
        format!(
            "[LibraryImport(\"acacia_ffi\")]\n{CDECL}\n\
             internal static unsafe partial ulong acacia_listen(byte mode, {pointer} callback);\n"
        )
    };
    let parsed = |source: &str| {
        let mut imports = Vec::new();
        parse_managed_imports(Path::new("fixture.cs"), source, &mut imports)
            .expect("parse function pointer fixture");
        imports.remove(0).signature.params
    };

    let accepted = declaration("delegate* unmanaged[Cdecl]<ulong, int, byte>");
    assert!(marshalling_errors(&accepted).is_empty(), "{accepted}");
    assert_eq!(
        parsed(&accepted),
        [
            AbiType::U8,
            AbiType::FnPointer(Box::new(AbiSignature {
                returns: AbiType::U8,
                params: vec![AbiType::U64, AbiType::I32],
            })),
        ]
    );

    // Another calling convention is not the C ABI the export takes.
    let other_convention = parsed(&declaration("delegate* unmanaged<ulong, int, byte>"));
    assert!(
        matches!(other_convention[1], AbiType::Named(_)),
        "{other_convention:?}"
    );

    let unmarshalled = declaration("delegate* unmanaged[Cdecl]<ulong, char, byte>");
    let errors = marshalling_errors(&unmarshalled);
    assert!(
        errors.iter().any(|error| error
            .contains("non-blittable delegate* unmanaged[Cdecl]<ulong, char, byte> parameter")),
        "{errors:#?}"
    );
}
