use super::*;

fn api_type(namespace: &str, name: &str, display: &str) -> ApiType {
    ApiType {
        namespace: namespace.to_string(),
        name: name.to_string(),
        display: display.to_string(),
        kind: "class".to_string(),
    }
}

#[test]
fn interop_types_are_internal_and_the_public_ffi_type_is_not() {
    for name in [
        "NativeMethods",
        "LayoutHashes",
        "StatusCode",
        "FfiCallMode",
        "FfiGeneric`1",
        "NativeMethods.Inner",
        "Outer.NativeMethods",
    ] {
        assert!(is_internal(name), "{name} should be internal");
    }
    for name in [
        "FfiRenderMode",
        "Transform",
        "NativeMethodsHelper",
        "Outer`1.Inner",
    ] {
        assert!(!is_internal(name), "{name} should be public");
    }
}

#[test]
fn page_paths_replace_arity_ticks_and_keep_nesting() {
    let entry = entry(api_type(
        "Acacia.Engine.Collections",
        "RingBuffer`1.Enumerator",
        "RingBuffer<T>.Enumerator",
    ));
    assert_eq!(entry.group, "Acacia.Engine.Collections");
    assert_eq!(entry.name, "RingBuffer<T>.Enumerator");
    assert_eq!(
        entry.path,
        "Acacia.Engine.Collections.RingBuffer<T>.Enumerator"
    );
    assert_eq!(
        entry.page,
        "api/csharp/Acacia.Engine.Collections/RingBuffer-1.Enumerator.md"
    );
}

#[test]
fn same_name_with_another_arity_gets_another_page() {
    assert_ne!(
        entry(api_type("A", "Foo", "Foo")).page,
        entry(api_type("A", "Foo`1", "Foo<T>")).page
    );
}

#[test]
fn the_global_namespace_has_a_group_of_its_own() {
    let entry = entry(api_type("", "Program", "Program"));
    assert_eq!(entry.group, "global");
    assert_eq!(entry.path, "Program");
    assert_eq!(entry.page, "api/csharp/global/Program.md");
}
