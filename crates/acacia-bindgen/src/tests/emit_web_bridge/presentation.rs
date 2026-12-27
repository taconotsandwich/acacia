#[test]
fn buffer_release_bridge_copies_owned_results_and_releases_each_heap_once() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let workspace_model = ApiModel::load_workspace(&root).unwrap();
    let workspace_bridge = emit_web_bridge_rust(&workspace_model);
    assert!(
        workspace_bridge
            .rust_source
            .contains("acacia_ui_document_get_element_by_id")
    );
    assert!(
        workspace_bridge
            .rust_source
            .contains("acacia_ui_element_get_text_content")
    );
    assert!(workspace_bridge.rust_source.contains("acacia_events_drain"));

    let model = ApiModel::load_str(
        r#"
[[types]]
name = "u8"
kind = "primitive"

[[types]]
name = "i32"
kind = "primitive"

[[types]]
name = "StatusCode"
kind = "enum"
repr = "i32"
variants = ["Ok", "InvalidArgument"]

[[functions]]
name = "acacia_test_owned_execute"
returns = "StatusCode"
params = [
    { name = "input", type = "*const u8" },
    { name = "input_len", type = "i32" },
    { name = "out_message", type = "*mut *mut u8", web_buffer_release = "acacia_test_owned_release" },
    { name = "out_len", type = "*mut i32", web_single_value = true },
]

[[functions]]
name = "acacia_test_owned_release"
web_release_buffer = true
returns = "StatusCode"
params = [
    { name = "message", type = "*mut u8" },
    { name = "len", type = "i32" },
]
"#,
    )
    .unwrap();
    let bridge = emit_web_bridge_rust(&model);
    assert!(
        bridge
            .rust_source
            .contains("out_message: *mut *mut u8, out_len: *mut i32")
    );
    let mut script = emit_web_bridge_js(&model);
    script.push_str(r#"
const assert = (condition, message) => { if (!condition) throw new Error(message); };
const managedMemory = new WebAssembly.Memory({ initial: 1 });
const managedAllocations = new Set();
let nextManaged = 1024;
let failManagedAllocation = false;
const dotHeap = () => new Uint8Array(managedMemory.buffer);
const dotMalloc = size => {
  if (failManagedAllocation) return 0;
  managedMemory.grow(1);
  const ptr = nextManaged;
  nextManaged += size + 8;
  managedAllocations.add(ptr);
  return ptr;
};
const dotFree = ptr => { assert(managedAllocations.delete(ptr), "duplicate managed free"); };
const rustMemory = new WebAssembly.Memory({ initial: 1 });
const allocations = new Map();
let nextRust = 1024;
let releaseCalls = 0;
let executeCalls = 0;
const rustHeap = () => new Uint8Array(rustMemory.buffer);
const rustView = () => new DataView(rustMemory.buffer);
const allocate = (size, align) => {
  nextRust = Math.ceil(nextRust / align) * align;
  const ptr = nextRust;
  nextRust += size + 8;
  allocations.set(ptr, { size, align });
  return ptr;
};
const release = (ptr, size, align) => {
  const allocation = allocations.get(ptr);
  assert(allocation && allocation.size === size && allocation.align === align,
    `invalid or duplicate Rust free ${ptr}/${size}/${align}`);
  allocations.delete(ptr);
};
const response = Uint8Array.of(0, 1, 255, 0, 17);
const rust = {
  memory: rustMemory,
  acacia_web_bridge_alloc: allocate,
  acacia_web_bridge_free: release,
  acacia_test_owned_execute(input, len, output, outLen) {
    executeCalls++;
    assert(allocations.get(output).size === 4, "output pointer slot must contain a wasm32 pointer");
    assert(allocations.get(outLen).size === 4, "output length slot must contain one i32");
    assert(len === 3 && rustHeap()[input + 2] === 93, "input bytes");
    if (rustHeap()[input] === 0) {
      rustView().setUint32(output, 0, true);
      rustView().setInt32(outLen, 0, true);
      return 1;
    }
    const ptr = allocate(response.length, 1);
    rustHeap().set(response, ptr);
    rustView().setUint32(output, ptr, true);
    rustView().setInt32(outLen, response.length, true);
    return 0;
  },
  acacia_test_owned_release(ptr, len) {
    releaseCalls++;
    release(ptr, len, 1);
  },
};
const bridge = installAcaciaWebBridge(rust);
const invoke = (name, args) => bridge.invoke(name, dotHeap, dotMalloc, dotFree, args);
for (let i = 0; i < 10; i++) {
  dotHeap().set([1, 22, 93], 64);
  const status = invoke("acacia_test_owned_execute", [64, 3, 128, 132]);
  assert(status === 0, `execute status ${status}`);
  const view = new DataView(managedMemory.buffer);
  const ptr = view.getUint32(128, true);
  const len = view.getInt32(132, true);
  assert(len === response.length, "output length");
  assert(dotHeap().subarray(ptr, ptr + len).every((byte, index) => byte === response[index]), "binary output");
  assert(allocations.size === 0, "Rust result and temporary slots must already be released");
  invoke("acacia_test_owned_release", [ptr, len]);
  assert(releaseCalls === i + 1, "managed release must not free or copy a Rust allocation again");
  assert(managedAllocations.size === 0, "managed result released");
}
dotHeap()[64] = 0;
assert(invoke("acacia_test_owned_execute", [64, 3, 128, 132]) === 1, "error status");
assert(new DataView(managedMemory.buffer).getUint32(128, true) === 0, "error output cleared");
assert(allocations.size === 0, "failed call leaked temporary allocations");
dotHeap()[64] = 1;
failManagedAllocation = true;
let allocationFailed = false;
try { invoke("acacia_test_owned_execute", [64, 3, 128, 132]); }
catch (error) { allocationFailed = error.message.includes("could not allocate output buffer"); }
assert(allocationFailed && allocations.size === 0, "managed allocation failure must release Rust result");
assert(executeCalls === 12, "each command must execute exactly once");
"#);
    run_js_module(&script);
}
