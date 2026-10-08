    #[test]
    fn js_bridge_executes_string_and_pointer_output_contract() {
        let model = ApiModel::load_str(
            r#"
            [[types]]
            name = "StatusCode"
            kind = "enum"
            variants = ["Ok", "ComponentNotFound"]

            [[types]]
            name = "u64"
            kind = "primitive"

            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "i32"
            kind = "primitive"

            [[types]]
            name = "f32"
            kind = "primitive"

            [[functions]]
            name = "acacia_ui_element_get_attribute"
            returns = "StatusCode"
            params = [
                { name = "element_handle", type = "u64" },
                { name = "name_ptr", type = "*const u8" },
                { name = "name_len", type = "i32" },
                { name = "out_ptr", type = "*mut *const u8" },
                { name = "out_len", type = "*mut i32" },
            ]

            [[functions]]
            name = "acacia_ui_hit_test_window"
            returns = "StatusCode"
            params = [
                { name = "canvas_entity", type = "u64" },
                { name = "x", type = "f32" },
                { name = "y", type = "f32" },
                { name = "out_handle", type = "*mut u64" },
            ]

            [[functions]]
            name = "acacia_ui_free_string"
            returns = "StatusCode"
            params = [
                { name = "ptr", type = "*const u8" },
                { name = "len", type = "i32" },
            ]
        "#,
        )
        .unwrap();

        let mut script = emit_web_bridge_js(&model);
        script.push_str(
            r#"

const encoder = new TextEncoder();
const decoder = new TextDecoder();

function assert(condition, message) {
  if (!condition) {
    throw new Error(message);
  }
}

const dotBuffer = new ArrayBuffer(4096);
const dotHeap = new Uint8Array(dotBuffer);
const dotView = new DataView(dotBuffer);
let dotNext = 512;
function dotMalloc(size) {
  const ptr = dotNext;
  dotNext += Math.max(1, size) + 8;
  return ptr;
}
function dotFree(_ptr) {}

const rustBuffer = new ArrayBuffer(4096);
const rustHeap = new Uint8Array(rustBuffer);
const rustView = new DataView(rustBuffer);
let rustNext = 1024;
const rustFrees = [];
function rustAlloc(size, align) {
  const ptr = rustNext;
  rustNext += Math.max(1, size) + Math.max(1, align);
  rustHeap.fill(0xcc, ptr, ptr + size);
  return ptr;
}
const rust = {
  memory: { buffer: rustBuffer },
  acacia_web_bridge_alloc(size, align) {
    return rustAlloc(size, align);
  },
  acacia_web_bridge_free(_ptr, _size, _align) {},
  acacia_ui_free_string(ptr, len) {
    rustFrees.push([Number(ptr), Number(len)]);
    return 0;
  },
  acacia_ui_element_get_attribute(_handle, namePtr, nameLen, outPtrPtr, outLenPtr) {
    const name = decoder.decode(rustHeap.subarray(Number(namePtr), Number(namePtr) + Number(nameLen)));
    if (name !== "data-action") {
      return 1;
    }
    const bytes = encoder.encode("play");
    const ptr = rustAlloc(bytes.length, 1);
    rustHeap.set(bytes, ptr);
    rustView.setUint32(Number(outPtrPtr), ptr, true);
    rustView.setInt32(Number(outLenPtr), bytes.length, true);
    return 0;
  },
  acacia_ui_hit_test_window(_canvasEntity, _x, _y, outHandle) {
    rustView.setBigUint64(Number(outHandle), 0x30000000en, true);
    return 0;
  },
};

const bridge = installAcaciaWebBridge(rust);

const namePtr = 64;
const nameBytes = encoder.encode("data-action");
dotHeap.set(nameBytes, namePtr);
const outPtrPtr = 128;
const outLenPtr = 132;
dotView.setUint32(outPtrPtr, 0xaaaaaaaa, true);
dotView.setInt32(outLenPtr, 777, true);

let status = bridge.invoke(
  "acacia_ui_element_get_attribute",
  () => dotHeap,
  dotMalloc,
  dotFree,
  [14n, namePtr, nameBytes.length, outPtrPtr, outLenPtr],
);
assert(status === 0, `attribute status ${status}`);
const dotStringPtr = dotView.getUint32(outPtrPtr, true);
const dotStringLen = dotView.getInt32(outLenPtr, true);
assert(dotStringLen === 4, `attribute length ${dotStringLen}`);
const attributeText = decoder.decode(dotHeap.subarray(dotStringPtr, dotStringPtr + dotStringLen));
assert(attributeText === "play", `attribute bytes '${attributeText}' at ${dotStringPtr}`);
assert(rustFrees.length === 1 && rustFrees[0][1] === 4, "rust string was not freed");

const missingPtr = 96;
const missingBytes = encoder.encode("missing");
dotHeap.set(missingBytes, missingPtr);
dotView.setUint32(outPtrPtr, 0xbbbbbbbb, true);
dotView.setInt32(outLenPtr, 777, true);
status = bridge.invoke(
  "acacia_ui_element_get_attribute",
  () => dotHeap,
  dotMalloc,
  dotFree,
  [14n, missingPtr, missingBytes.length, outPtrPtr, outLenPtr],
);
assert(status === 1, `missing attribute status ${status}`);
assert(dotView.getUint32(outPtrPtr, true) === 0, "missing attribute pointer was not cleared");
assert(dotView.getInt32(outLenPtr, true) === 0, "missing attribute length was not cleared");

const hitOutPtr = 160;
status = bridge.invoke(
  "acacia_ui_hit_test_window",
  () => dotHeap,
  dotMalloc,
  dotFree,
  [1n, 24, 32, hitOutPtr],
);
assert(status === 0, `hit-test status ${status}`);
assert(dotView.getBigUint64(hitOutPtr, true) === 0x30000000en, "hit-test output handle");
"#,
        );

        run_js_module(&script);
    }

    #[test]
    fn js_collision_reverse_dispatch_copies_full_capacity_and_calls_managed_once() {
        let model = ApiModel::load_str(
            r#"
            [[types]]
            name = "i32"
            kind = "primitive"
        "#,
        )
        .unwrap();

        let mut script = emit_web_bridge_js(&model);
        script.push_str(
            r#"
const assert = (condition, message) => { if (!condition) throw new Error(message); };
const rustMemory = new WebAssembly.Memory({ initial: 1 });
const managedBuffer = new ArrayBuffer(65536);
const managedHeap = new Uint8Array(managedBuffer);
let nextManaged = 1024;
let calls = 0;
const module = {
  HEAPU8: managedHeap,
  _malloc(size) { const ptr = nextManaged; nextManaged += Number(size); return ptr; },
  _free(_ptr) {},
};
const managed = {
  BrowserManagedVersion() { return 1; },
  BrowserInitializeForAcaciaHost() { return 0; },
  BrowserDispatchPacket(ptr, len) {
    calls++;
    assert(len === 160, `managed capacity ${len}`);
    assert(managedHeap[ptr + 64] === 8, "collision control kind was not copied");
    assert(managedHeap[ptr + 159] === 0x7b, "request tail was not copied");
    managedHeap[ptr] = 0x42;
    managedHeap[ptr + 159] = 0x5a;
    return 0;
  },
  BrowserPlayEnter() { return 0; },
  BrowserPlayBeginGeneration() { return 0; },
  BrowserPlayBeginExit() { return 0; },
  BrowserPlayExit() { return 0; },
  BrowserPlayFree() {},
  BrowserDataLoad() { return 0; },
  BrowserDataEvict() { return 0; },
  BrowserDataReload() { return 0; },
};
const rust = { memory: rustMemory };
await installAcaciaManagedBridge({ Module: module }, managedExportsFixture(module, managed), rust);
const rustHeap = new Uint8Array(rustMemory.buffer);
const rustView = new DataView(rustMemory.buffer);
const packetPtr = 128;
const packetLen = 160;
rustHeap.fill(0, packetPtr, packetPtr + packetLen);
rustView.setUint16(packetPtr + 8, 0x8002, true);
rustView.setBigUint64(packetPtr + 40, 11n, true);
rustView.setBigUint64(packetPtr + 56, 7n, true);
rustHeap[packetPtr + 64] = 8;
rustHeap[packetPtr + 159] = 0x7b;
const status = globalThis.__acaciaManagedDispatchPacket(packetPtr, packetLen);
assert(status === 0, `dispatch status ${status}`);
assert(calls === 1, `managed call count ${calls}`);
assert(rustHeap[packetPtr] === 0x42, "response head was not copied back");
assert(rustHeap[packetPtr + 159] === 0x5a, "response tail was not copied back");
"#,
        );
        run_js_module(&script);
    }

    #[test]
    fn js_managed_contract_uses_v1_abi_without_direct_reverse_exports() {
        let model = ApiModel::load_str(
            r#"
            [[types]]
            name = "i32"
            kind = "primitive"
        "#,
        )
        .unwrap();

        let content = emit_web_bridge_js(&model);
        assert!(content.contains(&format!(
            "const ACACIA_MANAGED_ABI_V1 = {};",
            crate::WEB_MANAGED_ABI_V1
        )));
        assert!(content.contains("findExport(exportsRoot, \"BrowserGetEntryPoints\")"));
        assert!(content.contains("addresses[0] !== ACACIA_MANAGED_ABI_V1"));
        assert!(content.contains("globalThis.__acaciaManagedDispatchPacket"));
        assert_eq!(
            content
                .matches("this.exports.BrowserDispatchPacket(")
                .count(),
            1
        );
        assert!(content.contains("this.copyRustToManaged(rustPtr, capacity)"));
        assert!(content.contains("this.copyManagedToRust(managedPtr, rustPtr, capacity)"));
        for removed in [
            "BrowserSyncToEcs",
            "BrowserSyncFromEcs",
            "__acaciaManagedSyncToEcs",
            "__acaciaManagedSyncFromEcs",
            "syncToEcs(",
            "syncFromEcs(",
            "__acaciaManagedOnAwake",
            "__acaciaManagedOnStart",
            "__acaciaManagedOnUpdate",
            "__acaciaManagedOnReferencesCollected",
            "__acaciaManagedSwapEvents",
            "BrowserOnAwake",
            "BrowserOnStart",
            "BrowserOnUpdate",
            "BrowserOnReferencesCollected",
            "BrowserSwapEvents",
            "__acaciaManagedOnCollision3D",
            "__acaciaManagedOnTrigger3D",
            "__acaciaManagedOnCollision2D",
            "__acaciaManagedOnTrigger2D",
            "BrowserOnCollision3D",
            "BrowserOnTrigger3D",
            "BrowserOnCollision2D",
            "BrowserOnTrigger2D",
        ] {
            assert!(
                !content.contains(removed),
                "managed ABI v1 must not contain direct reverse-dispatch symbol {removed}"
            );
        }
    }

    #[test]
    fn js_play_enter_defers_managed_free_and_syncs_rust_ownership() {
        let model = ApiModel::load_str(
            r#"
            [[types]]
            name = "i32"
            kind = "primitive"
        "#,
        )
        .unwrap();

        let mut script = emit_web_bridge_js(&model);
        script.push_str(
            r#"
const assert = (condition, message) => { if (!condition) throw new Error(message); };
const rustMemory = new WebAssembly.Memory({ initial: 1 });
const managedMemory = new WebAssembly.Memory({ initial: 1 });
let nextManaged = 1024;
let managedResponseFreed = 0;
let managedResponseAtFree = [];
let rustResponseFreed = 0;
const module = {
  HEAPU8: new Uint8Array(managedMemory.buffer),
  _malloc(size) { const ptr = nextManaged; nextManaged += Number(size); return ptr; },
  _free(_ptr) {},
};
const responsePtr = 4096;
const response = Uint8Array.from({ length: 32 }, (_value, index) => index + 1);
const managed = {
  BrowserManagedVersion() { return 1; },
  BrowserInitializeForAcaciaHost() { return 0; },
  BrowserDispatchPacket() { return 0; },
  BrowserPlayEnter(_bufPtr, _bufLen, outPtrPtr, outLenPtr) {
managedMemory.grow(1);
module.HEAPU8 = new Uint8Array(managedMemory.buffer);
module.HEAPU8.set(response, responsePtr);
const view = new DataView(managedMemory.buffer);
view.setUint32(outPtrPtr, responsePtr, true);
view.setInt32(outLenPtr, response.length, true);
return 3;
  },
  BrowserPlayBeginGeneration() { return 0; },
  BrowserPlayBeginExit() { return 0; },
  BrowserPlayExit() {},
  BrowserPlayFree(ptr) {
managedResponseFreed = ptr;
managedResponseAtFree = Array.from(module.HEAPU8.slice(ptr, ptr + response.length));
  },
  BrowserDataLoad() { return 0; },
  BrowserDataEvict() { return 0; },
  BrowserDataReload() { return 0; },
};
const rustResponsePtr = 8192;
const rust = {
  memory: rustMemory,
  acacia_web_bridge_alloc(size, align) {
assert(size === response.length, `response allocation size ${size}`);
assert(align === 1, `response allocation alignment ${align}`);
rustMemory.grow(1);
return rustResponsePtr;
  },
  acacia_web_bridge_free(ptr, size, align) {
assert(ptr === rustResponsePtr, `response free pointer ${ptr}`);
assert(size === response.length, `response free size ${size}`);
assert(align === 1, `response free alignment ${align}`);
rustResponseFreed++;
  },
};
await installAcaciaManagedBridge({ Module: module }, managedExportsFixture(module, managed), rust);
const inputPtr = 128;
const outPtrPtr = 256;
const outLenPtr = 260;
new Uint8Array(rustMemory.buffer).set(Uint8Array.of(1, 2, 3), inputPtr);
const created = globalThis.__acaciaManagedPlayEnter(inputPtr, 3, outPtrPtr, outLenPtr);
assert(created === 3, `created count ${created}`);
const rustView = new DataView(rustMemory.buffer);
assert(rustView.getUint32(outPtrPtr, true) === rustResponsePtr, "Rust response pointer");
assert(rustView.getInt32(outLenPtr, true) === response.length, "Rust response length");
const actual = new Uint8Array(rustMemory.buffer, rustResponsePtr, response.length);
assert(actual.every((value, index) => value === response[index]), "Rust response bytes");
assert(managedResponseFreed === 0, "managed response ownership must remain live");
actual.fill(0, 16, 24);
globalThis.__acaciaManagedPlayFree(rustResponsePtr);
assert(managedResponseFreed === responsePtr, "managed response was freed");
assert(
  managedResponseAtFree.every((value, index) =>
    index >= 16 && index < 24 ? value === 0 : value === response[index]),
  "Rust ownership markers were copied back before managed free");
assert(rustResponseFreed === 1, "Rust response was freed");
"#,
        );
        run_js_module(&script);
    }

    #[test]
    fn a_c_string_array_without_a_length_fails_instead_of_passing_nothing() {
        let model = ApiModel::load_str(
            r#"
[[types]]
name = "u8"
kind = "primitive"

[[functions]]
name = "acacia_shape"
returns = "void"
params = [{ name = "names", type = "*const *const u8" }]
"#,
        )
        .unwrap();
        let mut script = emit_web_bridge_js(&model);
        script.push_str(
            r#"
const rust = {
  memory: { buffer: new ArrayBuffer(4096) },
  acacia_web_bridge_alloc() { return 512; },
  acacia_web_bridge_free() {},
  acacia_shape() {},
};
const bridge = installAcaciaWebBridge(rust);
const managed = new Uint8Array(4096);
for (const pointer of [64, 0]) {
  let message = `the call with ${pointer} succeeded`;
  try {
    bridge.invoke('acacia_shape', () => managed, () => 0, () => {}, [pointer]);
  } catch (error) {
    message = error.message;
  }
  if (!message.includes('C string array') || !message.includes('acacia_shape')) throw new Error(message);
}
"#,
        );
        run_js_module(&script);
    }

    fn js_function_spec<'a>(js: &'a str, symbol: &str) -> &'a str {
        let start = js
            .find(&format!("\"{symbol}\""))
            .unwrap_or_else(|| panic!("browser JS bridge is missing {symbol}"));
        let spec = &js[start..];
        let end = spec
            .find("\n  },")
            .unwrap_or_else(|| panic!("browser JS bridge descriptor for {symbol} is incomplete"));
        &spec[..end]
    }

    fn run_js_module(script: &str) {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "acacia-bindgen-web-bridge-{}-{id}.mjs",
            std::process::id()
        ));
        let script = format!("{}\n{script}", include_str!("managed_fixture.js"));
        std::fs::write(&path, script).unwrap();
        let command = js_runtime_command();
        let output = std::process::Command::new(&command).arg(&path).output();
        let _ = std::fs::remove_file(&path);

        let output = output.unwrap_or_else(|err| {
            panic!("failed to run generated web bridge JS with {command}: {err}")
        });
        if !output.status.success() {
            panic!(
                "generated web bridge JS failed with {command}\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    fn js_runtime_command() -> String {
        if std::process::Command::new("bun")
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
        {
            return "bun".to_string();
        }
        "node".to_string()
    }
