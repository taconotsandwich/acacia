/**
 * Audio callbacks cross separate Rust and managed Wasm memories. Cached JS
 * heap views cannot address pages grown concurrently after those views were
 * created. Two single-memory Wasm modules copy through direct Wasm function
 * imports, without creating views, allocating scratch, or requiring multi-memory.
 * Each transfer checks both complete ranges before writing the destination.
 * The caller owns both ranges for the duration of the synchronous transfer.
 *
 * @typedef {(destination: number, source: number, bytes: number) => void} AudioMemoryCopy
 * @typedef {{toManaged: AudioMemoryCopy, toRust: AudioMemoryCopy}} AudioMemoryBridge
 */

/** @type {Map<boolean, {access: WebAssembly.Module, copy: WebAssembly.Module}>} */
const acaciaAudioMemoryModules = new Map();

/** @param {boolean} shared */
function audioMemoryModules(shared) {
    let modules = acaciaAudioMemoryModules.get(shared);
    if (modules) return modules;
    const access = audioMemoryCode(acaciaAudioAccessCode, 42, 27, shared);
    const copy = audioMemoryCode(acaciaAudioCopyCode, 48, 33, shared);
    modules = { access: new WebAssembly.Module(access), copy: new WebAssembly.Module(copy) };
    acaciaAudioMemoryModules.set(shared, modules);
    return modules;
}

/**
 * @param {number[]} original
 * @param {number} limitsOffset
 * @param {number} importLengthOffset
 * @param {boolean} shared
 */
function audioMemoryCode(original, limitsOffset, importLengthOffset, shared) {
    const code = original.slice();
    if (!shared) {
        // An unshared import omits its maximum so it also accepts a memory
        // created without an explicit maximum. Shared imports require one.
        code[limitsOffset] = 0;
        code.splice(limitsOffset + 2, 3);
        code[importLengthOffset] -= 3;
    }
    return new Uint8Array(code);
}

/**
 * Prepare once on the control thread or before the audio worker starts pumping.
 * Returned functions accept wasm32 addresses and byte counts, with no JS heap
 * access or JS function calls inside the copy loop. They observe memory growth
 * directly, including growth on another thread.
 * @param {WebAssembly.Memory} rust
 * @param {WebAssembly.Memory} managed
 * @returns {AudioMemoryBridge}
 */
export function createAcaciaAudioMemoryBridge(rust, managed) {
    if (!(rust instanceof WebAssembly.Memory) || !(managed instanceof WebAssembly.Memory) || rust === managed) {
        throw new TypeError("Audio memory bridge requires separate Rust and managed Wasm memories");
    }
    /** @param {WebAssembly.Memory} memory */
    const isShared = memory => typeof SharedArrayBuffer !== "undefined" && memory.buffer instanceof SharedArrayBuffer;
    const rustModules = audioMemoryModules(isShared(rust));
    const managedModules = audioMemoryModules(isShared(managed));
    const rustAccess = new WebAssembly.Instance(rustModules.access, { heap: { memory: rust } });
    const managedAccess = new WebAssembly.Instance(managedModules.access, { heap: { memory: managed } });
    const toManaged = new WebAssembly.Instance(managedModules.copy, {
        heap: { memory: managed }, source: rustAccess.exports,
    });
    const toRust = new WebAssembly.Instance(rustModules.copy, {
        heap: { memory: rust }, source: managedAccess.exports,
    });
    return {
        toManaged: /** @type {AudioMemoryCopy} */ (toManaged.exports.copy),
        toRust: /** @type {AudioMemoryCopy} */ (toRust.exports.copy),
        /** @param {number} address @returns {bigint} */
        rustLoad64: address => {
            rustAccess.exports.check(address, 8);
            return rustAccess.exports.load64(address);
        },
    };
}

// Wasm binaries below correspond to the WAT immediately above each one.
// Keeping the binaries here avoids a WAT compiler dependency in game builds.

/*
(module
  (import "heap" "memory" (memory 0 65536 shared))
  (func (export "check") (param $address i32) (param $length i32)
    local.get $address
    i64.extend_i32_u
    local.get $length
    i64.extend_i32_u
    i64.add
    memory.size
    i64.extend_i32_u
    i64.const 16
    i64.shl
    i64.gt_u
    if unreachable end)
  (func (export "load64") (param $address i32) (result i64)
    local.get $address
    i64.load align=1)
  (func (export "load8") (param $address i32) (result i32)
    local.get $address
    i32.load8_u))
*/
const acaciaAudioAccessCode = [
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x10, 0x03, 0x60, 0x02, 0x7f, 0x7f, 0x00,
    0x60, 0x01, 0x7f, 0x01, 0x7e, 0x60, 0x01, 0x7f, 0x01, 0x7f, 0x02, 0x13, 0x01, 0x04, 0x68, 0x65,
    0x61, 0x70, 0x06, 0x6d, 0x65, 0x6d, 0x6f, 0x72, 0x79, 0x02, 0x03, 0x00, 0x80, 0x80, 0x04, 0x03,
    0x04, 0x03, 0x00, 0x01, 0x02, 0x07, 0x1a, 0x03, 0x05, 0x63, 0x68, 0x65, 0x63, 0x6b, 0x00, 0x00,
    0x06, 0x6c, 0x6f, 0x61, 0x64, 0x36, 0x34, 0x00, 0x01, 0x05, 0x6c, 0x6f, 0x61, 0x64, 0x38, 0x00,
    0x02, 0x0a, 0x26, 0x03, 0x14, 0x00, 0x20, 0x00, 0xad, 0x20, 0x01, 0xad, 0x7c, 0x3f, 0x00, 0xad,
    0x42, 0x10, 0x86, 0x56, 0x04, 0x40, 0x00, 0x0b, 0x0b, 0x07, 0x00, 0x20, 0x00, 0x29, 0x00, 0x00,
    0x0b, 0x07, 0x00, 0x20, 0x00, 0x2d, 0x00, 0x00, 0x0b,
];

/*
(module
  (import "heap" "memory" (memory 0 65536 shared))
  (import "source" "check" (func $check (param i32 i32)))
  (import "source" "load64" (func $load64 (param i32) (result i64)))
  (import "source" "load8" (func $load8 (param i32) (result i32)))
  (func (export "copy") (param $destination i32) (param $source i32) (param $length i32)
    local.get $source
    local.get $length
    call $check
    local.get $destination
    i64.extend_i32_u
    local.get $length
    i64.extend_i32_u
    i64.add
    memory.size
    i64.extend_i32_u
    i64.const 16
    i64.shl
    i64.gt_u
    if unreachable end
    block $words_done
      loop $words
        local.get $length
        i32.const 8
        i32.lt_u
        br_if $words_done
        local.get $destination
        local.get $source
        call $load64
        i64.store align=1
        local.get $destination
        i32.const 8
        i32.add
        local.set $destination
        local.get $source
        i32.const 8
        i32.add
        local.set $source
        local.get $length
        i32.const 8
        i32.sub
        local.set $length
        br $words
      end
    end
    block $bytes_done
      loop $bytes
        local.get $length
        i32.eqz
        br_if $bytes_done
        local.get $destination
        local.get $source
        call $load8
        i32.store8
        local.get $destination
        i32.const 1
        i32.add
        local.set $destination
        local.get $source
        i32.const 1
        i32.add
        local.set $source
        local.get $length
        i32.const 1
        i32.sub
        local.set $length
        br $bytes
      end
    end))
*/
const acaciaAudioCopyCode = [
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x16, 0x04, 0x60, 0x02, 0x7f, 0x7f, 0x00,
    0x60, 0x01, 0x7f, 0x01, 0x7e, 0x60, 0x01, 0x7f, 0x01, 0x7f, 0x60, 0x03, 0x7f, 0x7f, 0x7f, 0x00,
    0x02, 0x41, 0x04, 0x04, 0x68, 0x65, 0x61, 0x70, 0x06, 0x6d, 0x65, 0x6d, 0x6f, 0x72, 0x79, 0x02,
    0x03, 0x00, 0x80, 0x80, 0x04, 0x06, 0x73, 0x6f, 0x75, 0x72, 0x63, 0x65, 0x05, 0x63, 0x68, 0x65,
    0x63, 0x6b, 0x00, 0x00, 0x06, 0x73, 0x6f, 0x75, 0x72, 0x63, 0x65, 0x06, 0x6c, 0x6f, 0x61, 0x64,
    0x36, 0x34, 0x00, 0x01, 0x06, 0x73, 0x6f, 0x75, 0x72, 0x63, 0x65, 0x05, 0x6c, 0x6f, 0x61, 0x64,
    0x38, 0x00, 0x02, 0x03, 0x02, 0x01, 0x03, 0x07, 0x08, 0x01, 0x04, 0x63, 0x6f, 0x70, 0x79, 0x00,
    0x03, 0x0a, 0x74, 0x01, 0x72, 0x00, 0x20, 0x01, 0x20, 0x02, 0x10, 0x00, 0x20, 0x00, 0xad, 0x20,
    0x02, 0xad, 0x7c, 0x3f, 0x00, 0xad, 0x42, 0x10, 0x86, 0x56, 0x04, 0x40, 0x00, 0x0b, 0x02, 0x40,
    0x03, 0x40, 0x20, 0x02, 0x41, 0x08, 0x49, 0x0d, 0x01, 0x20, 0x00, 0x20, 0x01, 0x10, 0x01, 0x37,
    0x00, 0x00, 0x20, 0x00, 0x41, 0x08, 0x6a, 0x21, 0x00, 0x20, 0x01, 0x41, 0x08, 0x6a, 0x21, 0x01,
    0x20, 0x02, 0x41, 0x08, 0x6b, 0x21, 0x02, 0x0c, 0x00, 0x0b, 0x0b, 0x02, 0x40, 0x03, 0x40, 0x20,
    0x02, 0x45, 0x0d, 0x01, 0x20, 0x00, 0x20, 0x01, 0x10, 0x02, 0x3a, 0x00, 0x00, 0x20, 0x00, 0x41,
    0x01, 0x6a, 0x21, 0x00, 0x20, 0x01, 0x41, 0x01, 0x6a, 0x21, 0x01, 0x20, 0x02, 0x41, 0x01, 0x6b,
    0x21, 0x02, 0x0c, 0x00, 0x0b, 0x0b, 0x0b,
];
