use std::path::Path;

use super::*;

const SAMPLE: &str = r#"
plugin = "my_physics"
namespace = "MyGame.Physics"

[[types]]
name = "BodyState"
kind = "enum"
repr = "u8"
variants = ["Asleep", "Awake"]

[[types]]
name = "BodyInfo"
kind = "struct"
fields = [
    { name = "mass", type = "f32" },
    { name = "state", type = "BodyState" },
    { name = "owner", type = "*const u8" },
]

[[functions]]
name = "step"
returns = "i32"
params = [{ name = "dt", type = "f32" }]
doc = "Advance the simulation."

[[functions]]
name = "read_body"
returns = "bool"
params = [{ name = "id", type = "u32" }, { name = "out", type = "*mut BodyInfo" }]

[[functions]]
name = "reset"
"#;

#[test]
fn sample_bindings_snapshot() {
    let bindings = emit(SAMPLE, None).unwrap();
    assert_eq!(bindings.c_header.0, "my_physics_api.h");
    assert_eq!(bindings.csharp.0, "MyPhysicsBindings.g.cs");
    assert_eq!(bindings.rust.0, "my_physics_bindings.rs");
    assert_eq!(bindings.rust_exports.0, "my_physics_exports.rs");
    insta::assert_snapshot!("c_header", bindings.c_header.1);
    insta::assert_snapshot!("csharp", bindings.csharp.1);
    insta::assert_snapshot!("rust", bindings.rust.1);
    insta::assert_snapshot!("rust_exports", bindings.rust_exports.1);
}

#[test]
fn csharp_imports_by_the_project_key_and_rust_by_the_plugin_name() {
    let bindings = emit(SAMPLE, Some("physics")).unwrap();
    assert!(
        bindings
            .csharp
            .1
            .contains("private const string Library = \"physics\";")
    );
    assert!(
        bindings
            .rust
            .1
            .contains("const PLUGIN: &str = \"my_physics\";")
    );
}

#[test]
fn every_binding_signs_a_function_with_its_types_layouts() {
    let bindings = emit(SAMPLE, None).unwrap();
    let signature = "\"bool(u32,*mut {f32,u8,*const u8})\"";
    assert!(bindings.c_header.1.contains(signature));
    assert!(bindings.rust.1.contains(signature));
    assert!(bindings.rust_exports.1.contains(signature));
    assert!(bindings.csharp.1.contains(signature));
}

#[test]
fn a_struct_that_points_to_itself_is_named_inside_its_own_layout() {
    let source = "plugin = \"p\"\n[[types]]\nname = \"Node\"\nkind = \"struct\"\n\
                  fields = [{ name = \"value\", type = \"i32\" }, { name = \"next\", type = \"*mut Node\" }]\n\
                  [[functions]]\nname = \"head\"\nreturns = \"i32\"\n\
                  params = [{ name = \"list\", type = \"*const Node\" }]\n";
    let bindings = emit(source, None).unwrap();
    assert!(
        bindings
            .c_header
            .1
            .contains("\"i32(*const {i32,*mut Node})\""),
        "{}",
        bindings.c_header.1
    );
}

#[test]
fn an_api_file_without_a_plugin_name_is_refused() {
    assert_eq!(
        emit("[[functions]]\nname = \"step\"\n", None),
        Err(PluginBindingsError::MissingPluginName)
    );
}

#[test]
fn a_type_this_file_does_not_define_is_refused() {
    let source = "plugin = \"p\"\n[[functions]]\nname = \"f\"\nreturns = \"Entity\"\n";
    assert_eq!(
        emit(source, None),
        Err(PluginBindingsError::UnsupportedType {
            context: "f".into(),
            ty: "Entity".into(),
        })
    );
}

#[test]
fn a_bool_struct_field_is_refused() {
    let source = "plugin = \"p\"\n[[types]]\nname = \"S\"\nkind = \"struct\"\n\
                  fields = [{ name = \"on\", type = \"bool\" }]\n";
    assert_eq!(
        emit(source, None),
        Err(PluginBindingsError::BoolStructField("S.on".into()))
    );
}

#[test]
fn a_name_that_is_not_an_identifier_is_refused() {
    let source = "plugin = \"my-physics\"\n";
    assert_eq!(
        emit(source, None),
        Err(PluginBindingsError::InvalidIdentifier("my-physics".into()))
    );
}

#[test]
fn a_name_c_reserves_is_refused_because_c_cannot_escape_it() {
    let source = "plugin = \"p\"\n[[functions]]\nname = \"f\"\n\
                  params = [{ name = \"int\", type = \"i32\" }]\n";
    assert_eq!(
        emit(source, None),
        Err(PluginBindingsError::InvalidIdentifier("int".into()))
    );
}

#[test]
fn names_csharp_and_rust_reserve_are_escaped() {
    let source = "plugin = \"p\"\n[[functions]]\nname = \"f\"\n\
                  params = [{ name = \"out\", type = \"i32\" }, { name = \"type\", type = \"i32\" }]\n";
    let bindings = emit(source, None).unwrap();
    assert!(bindings.csharp.1.contains("f(int @out, int type)"));
    assert!(bindings.rust.1.contains("f(out: i32, r#type: i32)"));
    assert!(bindings.rust.1.contains("function(out, r#type)"));
    assert!(bindings.c_header.1.contains("f(int32_t out, int32_t type)"));
}

/// Each language's output is checked in to a fixture that a real toolchain builds and
/// runs: the C plugin, the linked host, and the C# script test assembly.
#[test]
fn generated_fixtures_match_their_api_files() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let fixtures = crates.join("acacia-dylib/tests/fixtures");
    let read = |path: &Path| std::fs::read_to_string(path).unwrap();
    let hint = "regenerate it with acacia-bindgen --plugin-api";

    let c = emit(&read(&fixtures.join("c-plugin/c_plugin.toml")), None).unwrap();
    assert_eq!(
        read(&fixtures.join("c-plugin").join(&c.c_header.0)),
        c.c_header.1,
        "{hint}"
    );

    let linked = emit(
        &read(&fixtures.join("linked-host/linked-plugin-b/linked_plugin_b.toml")),
        None,
    )
    .unwrap();
    assert_eq!(
        read(&fixtures.join("linked-host/src").join(&linked.rust.0)),
        linked.rust.1,
        "{hint}"
    );
    assert_eq!(
        read(
            &fixtures
                .join("linked-host/linked-plugin-b/src")
                .join(&linked.rust_exports.0)
        ),
        linked.rust_exports.1,
        "{hint}"
    );

    let managed = emit(&read(&fixtures.join("test-plugin/test_plugin.toml")), None).unwrap();
    assert_eq!(
        read(
            &fixtures
                .join("test-plugin/src")
                .join(&managed.rust_exports.0)
        ),
        managed.rust_exports.1,
        "{hint}"
    );
    assert_eq!(
        read(
            &crates
                .join("acacia-script-cs/tests/fixtures/ScriptTestAssembly")
                .join(&managed.csharp.0)
        ),
        managed.csharp.1,
        "{hint}"
    );
}
