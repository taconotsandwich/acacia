#[test]
fn native_managed_exports_validate_the_table_before_installing_callbacks() {
    let mut script = emit_web_bridge_js(&ApiModel::default());
    script.push_str(r#"
import assert from 'node:assert/strict';
const module = { HEAPU8: new Uint8Array(65536), _malloc() { return 32; }, _free() {} };
const callbacks = Object.fromEntries([
  'BrowserInitializeForAcaciaHost', 'BrowserDispatchPacket', 'BrowserPlayEnter',
  'BrowserPlayBeginGeneration', 'BrowserPlayBeginExit', 'BrowserPlayExit',
  'BrowserPlayFree', 'BrowserDataLoad', 'BrowserDataEvict', 'BrowserDataReload',
].map(name => [name, () => 23]));
const exports = managedExportsFixture(module, callbacks);
const valid = await exports.BrowserGetEntryPoints();
const rust = { memory: new WebAssembly.Memory({ initial: 1 }) };
const unsupportedVersion = valid.replace(/^[^,]+/, String(ACACIA_MANAGED_ABI_VERSION + 1));
for (const invalid of ['', `${ACACIA_MANAGED_ABI_VERSION},2`, unsupportedVersion,
    valid.replace(/^[^,]+/, ''), valid.replace(',101,', ',0,'), valid.replace(',101,', ',4294967296,'),
    valid.replace(',101,', ',NaN,'), valid.replace(',101,', ',-1,')]) {
  await assert.rejects(installAcaciaManagedBridge({ Module: module }, {
    BrowserGetEntryPoints: async () => invalid,
  }, rust));
  assert.equal(globalThis.__acaciaManagedHasScripts, undefined);
}
const helper = module._acacia_web_managed_call_2;
delete module._acacia_web_managed_call_2;
await assert.rejects(installAcaciaManagedBridge({ Module: module }, exports, rust), /native entry is missing/);
module._acacia_web_managed_call_2 = helper;
let ready;
const installing = installAcaciaManagedBridge({ Module: module }, {
  BrowserGetEntryPoints: () => new Promise(resolve => { ready = resolve; }),
}, rust);
assert.equal(globalThis.__acaciaManagedHasScripts, undefined);
ready(valid);
const bridge = await installing;
assert.equal(globalThis.__acaciaManagedHasScripts(), true);
assert.equal(globalThis.__acaciaManagedInit(), 23);
assert.equal(bridge.testDispatcher, undefined);
"#);
    run_js_module(&script);
}

#[test]
fn native_managed_callbacks_preserve_type_ids_and_copy_test_responses_once() {
    let mut script = emit_web_bridge_js(&ApiModel::default());
    script.push_str(r#"
import assert from 'node:assert/strict';
const memory = new WebAssembly.Memory({ initial: 1, maximum: 64, shared: true });
// Match Chromium's text-codec restriction even when the JS test runner accepts shared views.
globalThis.TextDecoder = class extends TextDecoder {
  decode(input, options) {
    assert(!(input.buffer instanceof SharedArrayBuffer));
    return super.decode(input, options);
  }
};
globalThis.TextEncoder = class extends TextEncoder {
  encodeInto(input, output) {
    assert(!(output.buffer instanceof SharedArrayBuffer));
    return super.encodeInto(input, output);
  }
};
const allocations = new Set();
let next = 1024;
const module = {
  HEAPU8: new Uint8Array(memory.buffer),
  _malloc(length) {
    const ptr = next;
    next += Math.max(1, length);
    memory.grow(1);
    this.HEAPU8 = new Uint8Array(memory.buffer);
    allocations.add(ptr);
    return ptr;
  },
  _free(ptr) { assert(allocations.delete(ptr)); },
};
let requests = 0;
let copies = 0;
let response;
let fail = false;
const callbacks = {
  BrowserInitializeForAcaciaHost() { return 0; }, BrowserDispatchPacket() { return 0; },
  BrowserPlayEnter() { return 0; }, BrowserPlayBeginGeneration() { return 0; },
  BrowserPlayBeginExit() { return 0; }, BrowserPlayExit() { return 0; }, BrowserPlayFree() {},
  BrowserDataLoad(asset, assetLength, type, payload, payloadLength) {
    assert.equal(type, BigInt.asIntN(64, 0xfedcba9876543210n));
    assert.deepEqual([...module.HEAPU8.subarray(asset, asset + assetLength)], [97, 98]);
    assert.deepEqual([...module.HEAPU8.subarray(payload, payload + payloadLength)], [3, 4, 5]);
    return 19;
  },
  BrowserDataEvict() { return 0; }, BrowserDataReload() { return 0; },
  BrowserDispatchTests(request, length, output, capacity) {
    if (fail) return -3;
    if (length > 0) {
      requests++;
      assert.equal(output, 0);
      assert.equal(capacity, 0);
      response = new TextEncoder().encode(new TextDecoder().decode(module.HEAPU8.slice(request, request + length)) + ' response');
    } else {
      copies++;
      assert.equal(request, 0);
      assert.equal(capacity, response.length);
      module.HEAPU8.set(response, output);
    }
    return response.length;
  },
};
const rust = { memory: new WebAssembly.Memory({ initial: 1 }) };
const bridge = await installAcaciaManagedBridge({ Module: module }, managedExportsFixture(module, callbacks), rust);
new Uint8Array(rust.memory.buffer).set([97, 98, 3, 4, 5], 16);
assert.equal(globalThis.__acaciaManagedDataLoad(16, 2, 0xfedcba9876543210n, 18, 3), 19);
assert.equal(bridge.testDispatcher('測試'), '測試 response');
assert.equal(requests, 1);
assert.equal(copies, 1);
assert.equal(allocations.size, 0);
bridge.writeDispatchFatal(16384, 128, { opcode: 7, requestId: 9n, storageEpoch: 3n }, '測試');
const fatal = new DataView(module.HEAPU8.buffer, 16384, 128);
assert.equal(fatal.getUint32(12, true), 12);
assert.equal(fatal.getBigUint64(40, true), 9n);
assert.equal(fatal.getBigUint64(56, true), 3n);
const detail = module.HEAPU8.slice(16448, 16448 + fatal.getUint32(36, true));
assert.equal(new TextDecoder().decode(detail), 'Managed browser dispatch failed: 測試');
fail = true;
assert.throws(() => bridge.testDispatcher('failed request'), /dispatcher failed: -3/);
assert.equal(allocations.size, 0);
"#);
    run_js_module(&script);
}
