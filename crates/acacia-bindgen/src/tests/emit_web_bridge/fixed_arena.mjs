import assert from "node:assert/strict";

const PAGE_BYTES = 131_072;
const PAGE_OFFSET = 65_536;
const EMPTY_WORD_OFFSET = 12;
const SLOT_WORD_OFFSET = 16;

for (const shared of [false, true]) {
  const managed = new WebAssembly.Memory({ initial: 2, maximum: 16, shared });
  const memory = new WebAssembly.Memory({ initial: 4, maximum: 16, shared });
  const allocations = new Map();
  let nextScratch = 4_096;
  let pageLookupCalls = 0;
  let publishedWords = null;

  const setHeader = (wordOffset, generation, len) => {
    const view = new DataView(memory.buffer);
    const addr = PAGE_OFFSET + wordOffset * 8;
    view.setUint32(addr, generation, true);
    view.setUint32(addr + 4, len, true);
  };

  setHeader(EMPTY_WORD_OFFSET, 7, 0);
  setHeader(SLOT_WORD_OFFSET, 1, 16);
  const initialPayload = new Uint8Array([
    10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
  ]);
  new Uint8Array(memory.buffer).set(initialPayload, PAGE_OFFSET + SLOT_WORD_OFFSET * 8 + 8);

  const rust = {
    memory,
    acacia_web_bridge_alloc(bytes, align) {
      nextScratch = Math.ceil(nextScratch / align) * align;
      const pointer = nextScratch;
      nextScratch += bytes;
      allocations.set(pointer, [bytes, align]);
      return pointer;
    },
    acacia_web_bridge_free(pointer, bytes, align) {
      assert.deepEqual(allocations.get(pointer), [bytes, align]);
      allocations.delete(pointer);
    },
    acacia_script_fixed_arena_page_address(page, outAddress) {
      pageLookupCalls++;
      if (page !== 0) return 1;
      new DataView(memory.buffer).setBigUint64(outAddress, BigInt(PAGE_OFFSET), true);
      return 0;
    },
    acacia_script_fixed_arena_slot_lookup(entity, typeId, attachmentId, outPage, outWordOffset, outLen, outGen) {
      const view = new DataView(memory.buffer);
      view.setUint16(outPage, 0, true);
      view.setUint16(outWordOffset, SLOT_WORD_OFFSET, true);
      view.setUint32(outLen, 16, true);
      view.setUint32(outGen, 1, true);
      return 0;
    },
    acacia_script_fixed_fields_publish(wordsPtr, wordCount) {
      const view = new DataView(memory.buffer);
      publishedWords = [];
      for (let i = 0; i < wordCount; i++) {
        publishedWords.push(view.getBigUint64(wordsPtr + i * 8, true));
      }
      return 0;
    },
  };

  const bridge = installAcaciaWebBridge(rust);
  const managedHeap = () => new Uint8Array(managed.buffer);
  const managedView = () => new DataView(managed.buffer);
  const forbidden = () => {
    throw new Error("Unexpected managed allocator call");
  };

  // Raw page-address export must never be callable via WebBridge.invoke.
  assert.throws(
    () => bridge.invoke("acacia_script_fixed_arena_page_address", managedHeap, forbidden, forbidden, [0, 1024]),
    /has no ABI descriptor/,
  );

  // Slot lookup marshals all four FixedBlobSlot fields back into managed memory.
  assert.equal(
    bridge.invoke(
      "acacia_script_fixed_arena_slot_lookup",
      managedHeap,
      forbidden,
      forbidden,
      [11n, 22n, 33n, 512, 514, 516, 520],
    ),
    0,
  );
  assert.equal(managedView().getUint16(512, true), 0);
  assert.equal(managedView().getUint16(514, true), SLOT_WORD_OFFSET);
  assert.equal(managedView().getUint32(516, true), 16);
  assert.equal(managedView().getUint32(520, true), 1);

  const release = installAcaciaFixedArenaHost(rust, { wasmMemory: managed });
  const host = globalThis.__acaciaFixedArena;
  assert.ok(host);

  // Zero-byte slot liveness probe succeeds without touching managed pointer 0.
  assert.equal(host.read(0, EMPTY_WORD_OFFSET, 7, 0, 0, 0), 1);
  assert.equal(pageLookupCalls, 1);

  // Initial read and cached page lookup (count stays 1).
  assert.equal(host.read(0, SLOT_WORD_OFFSET, 1, 0, 2048, 16), 1);
  assert.equal(pageLookupCalls, 1);
  assert.deepEqual([...managedHeap().subarray(2048, 2064)], [...initialPayload]);
  assert.equal(allocations.size, 0);

  // Grow both Wasm linear memories mid-session and read/write slices.
  memory.grow(2);
  managed.grow(2);
  const patch = new Uint8Array([99, 98, 97, 96]);
  managedHeap().set(patch, 4096);
  assert.equal(host.write(0, SLOT_WORD_OFFSET, 1, 4, 4096, 4), 1);
  assert.equal(host.read(0, SLOT_WORD_OFFSET, 1, 0, 8192, 16), 1);
  assert.deepEqual(
    [...managedHeap().subarray(8192, 8208)],
    [10, 11, 12, 13, 99, 98, 97, 96, 18, 19, 20, 21, 22, 23, 24, 25],
  );

  // Reject null pointer on non-zero slice, out-of-bounds slice, unallocated page, and stale generation.
  assert.equal(host.read(0, SLOT_WORD_OFFSET, 1, 0, 0, 4), 0);
  assert.equal(host.write(0, SLOT_WORD_OFFSET, 1, 0, 0, 4), 0);
  assert.equal(host.read(0, SLOT_WORD_OFFSET, 1, 12, 2048, 5), 0);
  assert.equal(host.write(0, SLOT_WORD_OFFSET, 1, 12, 2048, 5), 0);
  assert.equal(host.read(1, SLOT_WORD_OFFSET, 1, 0, 2048, 4), 0);
  assert.equal(host.read(0, SLOT_WORD_OFFSET, 2, 0, 2048, 4), 0);
  assert.equal(host.write(0, SLOT_WORD_OFFSET, 2, 0, 2048, 4), 0);

  // Dropping the slot zeroes generation in the header; liveness check immediately fails.
  setHeader(SLOT_WORD_OFFSET, 0, 16);
  assert.equal(host.read(0, SLOT_WORD_OFFSET, 1, 0, 0, 0), 0);
  assert.equal(host.write(0, SLOT_WORD_OFFSET, 1, 0, 2048, 4), 0);

  // Verify acacia_script_fixed_fields_publish copies all 5*N words (2 records = 10 u64s).
  const expectedWords = [
    1n, 2n, 3n, 4n, 5n,
    6n, 7n, 8n, 9n, 10n,
  ];
  for (let i = 0; i < expectedWords.length; i++) {
    managedView().setBigUint64(16_384 + i * 8, expectedWords[i], true);
  }
  assert.equal(
    bridge.invoke("acacia_script_fixed_fields_publish", managedHeap, forbidden, forbidden, [16_384, 10]),
    0,
  );
  assert.deepEqual(publishedWords, expectedWords);
  assert.equal(allocations.size, 0);
  assert.ok(PAGE_BYTES >= PAGE_OFFSET);

  release();
  assert.equal(globalThis.__acaciaFixedArena, undefined);
}
