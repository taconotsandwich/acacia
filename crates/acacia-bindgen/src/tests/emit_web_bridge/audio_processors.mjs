import assert from "node:assert/strict";

for (const shared of [false, true]) {
  const managed = new WebAssembly.Memory({ initial: 1, maximum: 8, shared });
  const memory = new WebAssembly.Memory({ initial: 1, maximum: 8, shared });
  const forbidden = () => { throw new Error("Foreign function-table index reached Rust"); };
  const allocations = new Map();
  let next = 4096;
  let calls = 0;
  let fail = false;
  const dsp = functionSpecs.acacia_audio_processor_register_effect.audioProcessor;
  const spatial = functionSpecs.acacia_audio_processor_register_spatializer.audioProcessor;
  const rust = {
    memory,
    acacia_web_bridge_alloc(bytes, align) {
      next = Math.ceil(next / align) * align;
      const pointer = next;
      next += bytes;
      allocations.set(pointer, [bytes, align]);
      return pointer;
    },
    acacia_web_bridge_free(pointer, bytes, align) {
      assert.deepEqual(allocations.get(pointer), [bytes, align]);
      allocations.delete(pointer);
    },
    acacia_audio_processor_register_effect: forbidden,
    acacia_audio_processor_register_spatializer: forbidden,
    register_web_audio_effect(name, length, parameters, count, descriptor, output) {
      calls++;
      assert.equal(descriptor, 128 + dsp.common);
      assert.equal(count, 1);
      assert.equal(new TextDecoder().decode(new Uint8Array(memory.buffer, name, length).slice()), "echo");
      const view = new DataView(memory.buffer);
      for (const [index, expected] of [[0, [103,97,105,110]], [1, [1,2,3]]]) {
        const field = dsp.borrows[index];
        const pointer = view.getUint32(parameters + field.pointerOffset, true);
        assert.notEqual(pointer, index === 0 ? 700 : 800);
        assert.deepEqual([...new Uint8Array(memory.buffer, pointer, expected.length)], expected);
      }
      if (fail) return 2;
      memory.grow(1);
      managed.grow(1);
      new DataView(memory.buffer).setBigUint64(output, 0xfedcba9876543210n, true);
      return 0;
    },
    register_web_audio_spatializer(name, length, descriptor, direction, output) {
      calls++;
      assert.equal(length, 4);
      assert.equal(descriptor, 256 + spatial.common);
      assert.equal(direction, 76543);
      new DataView(memory.buffer).setBigUint64(output, 0x123456789abcdef0n, true);
      return 0;
    },
  };
  const module = { wasmMemory: managed };
  for (const name of ["context_bytes", "context_copy", "context_free", "instance_bytes", "create", "destroy", "process", "reset", "frames", "parameter", "direction"]) {
    module[`_acacia_web_processor_${name}`] = forbidden;
  }
  const release = installAcaciaAudioProcessorHost(memory, module);
  const bridge = installAcaciaWebBridge(rust);
  const heap = () => new Uint8Array(managed.buffer);
  const view = () => new DataView(managed.buffer);
  heap().set([101,99,104,111], 64);
  heap().fill(0xab, 128, 128 + dsp.size);
  heap().fill(0xcd, 256, 256 + spatial.size);
  view().setUint32(128 + dsp.parameters, 512, true);
  view().setUint32(128 + dsp.count, 1, true);
  for (const [index, pointer, bytes] of [[0,700,[103,97,105,110]], [1,800,[1,2,3]]]) {
    const field = dsp.borrows[index];
    view().setUint32(512 + field.pointerOffset, pointer, true);
    view().setUint32(512 + field.lengthOffset, bytes.length, true);
    heap().set(bytes, pointer);
  }
  view().setUint32(256 + spatial.direction, 76543, true);
  assert.equal(bridge.invoke("acacia_audio_processor_register_effect", heap, forbidden, forbidden, [64,4,128,1024]), 0);
  assert.equal(view().getBigUint64(1024, true), 0xfedcba9876543210n);
  assert.equal(allocations.size, 0);
  assert.equal(bridge.invoke("acacia_audio_processor_register_spatializer", heap, forbidden, forbidden, [64,4,256,1024]), 0);
  assert.equal(view().getBigUint64(1024, true), 0x123456789abcdef0n);
  assert.equal(allocations.size, 0);
  fail = true;
  assert.equal(bridge.invoke("acacia_audio_processor_register_effect", heap, forbidden, forbidden, [64,4,128,1024]), 2);
  assert.equal(view().getBigUint64(1024, true), 0x123456789abcdef0n);
  assert.equal(allocations.size, 0);
  const before = calls;
  view().setUint32(512 + dsp.borrows[0].pointerOffset, 0xffffff00, true);
  assert.throws(() => bridge.invoke("acacia_audio_processor_register_effect", heap, forbidden, forbidden, [64,4,128,1024]), /Invalid borrowed memory/);
  assert.equal(allocations.size, 0);
  assert.equal(calls, before);
  assert.throws(() => bridge.invoke("foreign_processor_register", forbidden, forbidden, forbidden, [64,4,128,1024]), /cannot transfer callbacks/);
  release();
  assert.equal(globalThis.__acaciaAudioMemory, undefined);
  assert.equal(globalThis.__acaciaAudioProcessors, undefined);
  assert.throws(() => installAcaciaAudioProcessorHost(memory, { wasmMemory: managed }), /entry is missing/);
}
