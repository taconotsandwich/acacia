/// A void pointer is the address of a Rust allocation that managed code only stores and hands
/// back, so it has no size to copy and must reach Rust unchanged.
#[test]
fn void_pointers_pass_their_address_by_value() {
    let model = load_params(
        r#"{ name = "owned", type = "*mut void" }, { name = "borrowed", type = "*const void" }"#,
    )
    .unwrap();
    let func = &model.functions[0];
    for (index, param) in func.params.iter().enumerate() {
        let lowered = lowered_js_param(&model, func, index, param);
        assert!(
            matches!(&lowered, JsParamSpec::Scalar { ty } if ty == "i32"),
            "{}.{}: {lowered:?}",
            func.name,
            param.name
        );
    }
}

/// An owned object crosses as a generational `u64` id. Its high half is the generation, so the
/// bridge must hand back every bit of it, beyond what a JS number holds exactly.
#[test]
fn an_opaque_handle_reaches_rust_as_the_id_managed_holds() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    let mut script = emit_web_bridge_js(&model);
    script.push_str(
        r#"
const managed = new Uint8Array(4096);
const native = new Uint8Array(4096);
const created = 0xfffffffe00000003n;
const disposed = [];
let allocated = 0;
const rust = {
  memory: { buffer: native.buffer },
  acacia_web_bridge_alloc(size) { allocated += size; return 512; },
  acacia_web_bridge_free() {},
  acacia_tilemap2d_tile_data_new() { return created; },
  acacia_tilemap2d_tile_data_dispose(data) { disposed.push(data); },
  acacia_tilemap2d_tile_data_set_tile(data) { return data === created ? 0 : 9; },
};
const bridge = installAcaciaWebBridge(rust);
const invoke = (name, args) => bridge.invoke(name, () => managed,
  () => { throw new Error('unexpected managed allocation'); }, () => {}, args);
const handle = invoke('acacia_tilemap2d_tile_data_new', []);
if (handle !== created) throw new Error(`created handle became ${handle}`);
const status = invoke('acacia_tilemap2d_tile_data_set_tile', [handle, 1, 2, 3, 0, 0]);
if (status !== 0) throw new Error(`a write through the handle returned ${status}`);
invoke('acacia_tilemap2d_tile_data_dispose', [handle]);
if (disposed[0] !== created) throw new Error(`dispose received ${disposed[0]}`);
if (allocated !== 0) throw new Error(`copied ${allocated} bytes for a handle`);
"#,
    );
    run_js_module(&script);
}

#[test]
fn void_and_empty_struct_pointers_keep_distinct_element_sizes() {
    let model = ApiModel::load_str(
        r#"
[[types]]
name = "Empty"
kind = "struct"
fields = []

[[functions]]
name = "acacia_void_and_empty_pointers"
returns = "void"
params = [
    { name = "void_ptr_ptr", type = "*const *const void" },
    { name = "empty_ptr", type = "*const Empty" },
]
"#,
    )
    .unwrap();

    let js = emit_web_bridge_js(&model);
    let spec = js_function_spec(&js, "acacia_void_and_empty_pointers");
    assert!(
        spec.contains(
            concat!(
                r#"{ kind: "ptr", inner: "void", size: 0, align: 1, "#,
                r#"mutable: false, pointerDepth: 2, lengthParam: null, unsupported: true },"#,
            )
        ),
        "{spec}"
    );
    assert!(
        spec.contains(
            r#"{ kind: "ptr", inner: "Empty", size: 4, align: 1, mutable: false, pointerDepth: 1, lengthParam: null },"#
        ),
        "{spec}"
    );
}
