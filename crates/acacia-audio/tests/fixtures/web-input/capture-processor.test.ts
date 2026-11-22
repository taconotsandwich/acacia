import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../../../../acacia-audio-device/src/input/web/processor.js", import.meta.url), "utf8");

interface Packet {
  block: Float32Array;
  time: number;
  epoch: number;
  droppedFrames: number;
}

interface Processor {
  port: { onmessage(event: { data: Float32Array | number | string }): void };
  process(inputs: Float32Array[][]): boolean;
}

type Constructor = new (options: { processorOptions: { channels: number; chunkFrames: number; bufferCount: number; sourceChannel: number | null } }) => Processor;

function fixture(channels = 2, chunkFrames = 4, bufferCount = 3, sourceChannel: number | null = null) {
  let allocations = 0;
  let closed = false;
  const packets: Packet[] = [];
  const registration: { value?: Constructor } = {};
  const scope = {
    sampleRate: 48_000,
    currentFrame: 0,
    Float32Array: class extends Float32Array {
      constructor(length: number) { super(length); allocations++; }
    },
    AudioWorkletProcessor: class {
      port = {
        close() { closed = true; },
        postMessage(packet: Packet, transfer: ArrayBuffer[]) {
          // The list comes from the processor's own realm, so compare its entries.
          assert.equal(transfer.length, 1);
          assert.equal(transfer[0], packet.block.buffer);
          packets.push(packet);
        },
      };
    },
    registerProcessor(name: string, constructor: Constructor) {
      assert.equal(name, "acacia-capture");
      registration.value = constructor;
    },
  };
  runInNewContext(source, scope);
  const constructor = registration.value;
  if (!constructor) throw new Error("Capture processor was not registered");
  const processor = new constructor({ processorOptions: { channels, chunkFrames, bufferCount, sourceChannel } });
  return {
    processor, packets,
    allocations: () => allocations,
    closed: () => closed,
    run(input: number[][]) {
      const result = processor.process([input.map(values => Float32Array.from(values))]);
      scope.currentFrame += input[0]?.length ?? 0;
      return result;
    },
  };
}

test("a stalled receiver has bounded storage and receives an exact gap after recycling", () => {
  const f = fixture();
  for (let i = 0; i < 10; i++) f.run([[i, i, i, i]]);
  assert.equal(f.allocations(), 3);
  assert.equal(f.packets.length, 3);
  for (let i = 0; i < 3; i++) {
    assert.deepEqual(Array.from(f.packets[i].block), Array(8).fill(i));
    assert.equal(f.packets[i].time, i * 4 / 48_000);
  }
  f.processor.port.onmessage({ data: f.packets[0].block });
  f.run([[99, 98, 97, 96]]);
  assert.equal(f.allocations(), 3);
  assert.equal(f.packets.length, 4);
  assert.equal(f.packets[3].droppedFrames, 28);
  assert.equal(f.packets[3].time, 40 / 48_000);
  assert.deepEqual(Array.from(f.packets[3].block), [99, 99, 98, 98, 97, 97, 96, 96]);
  f.processor.port.onmessage({ data: "stop" });
  assert.equal(f.closed(), true);
  assert.equal(f.run([[1, 1, 1, 1]]), false);
  assert.equal(f.packets.length, 4);
});

test("partial chunks preserve order and a new epoch discards only the old partial chunk", () => {
  const f = fixture(2, 4, 2);
  f.run([[1, 2, 3], [11, 12, 13]]);
  assert.equal(f.packets.length, 0);
  f.run([[4, 5], [14, 15]]);
  assert.deepEqual(Array.from(f.packets[0].block), [1, 11, 2, 12, 3, 13, 4, 14]);
  assert.equal(f.packets[0].time, 0);
  f.processor.port.onmessage({ data: 1 });
  f.run([[6, 7, 8, 9], [16, 17, 18, 19]]);
  assert.deepEqual(Array.from(f.packets[1].block), [6, 16, 7, 17, 8, 18, 9, 19]);
  assert.equal(f.packets[1].epoch, 1);
  assert.equal(f.packets[1].time, 5 / 48_000);
  assert.equal(f.packets[1].droppedFrames, 0);
  assert.equal(f.allocations(), 2);
});

test("exhaustion within a quantum counts the tail and reports each gap once", () => {
  const f = fixture(1, 3, 2);
  f.run([[1, 2, 3, 4, 5, 6, 7, 8]]);
  assert.equal(f.packets.length, 2);
  f.run([[9, 10, 11, 12]]);
  f.processor.port.onmessage({ data: f.packets[0].block });
  f.run([[13, 14, 15, 16, 17]]);
  assert.equal(f.packets[2].droppedFrames, 6);
  assert.equal(f.packets[2].time, 12 / 48_000);
  assert.deepEqual(Array.from(f.packets[2].block), [13, 14, 15]);
  f.processor.port.onmessage({ data: f.packets[1].block });
  f.run([[18, 19, 20]]);
  assert.equal(f.packets[3].droppedFrames, 2);
  assert.equal(f.packets[3].time, 17 / 48_000);
  assert.deepEqual(Array.from(f.packets[3].block), [18, 19, 20]);
  assert.equal(f.allocations(), 2);
});

test("channel selection emits mono without averaging or substituting a missing channel", () => {
  const f = fixture(1, 4, 2, 1);
  f.run([[1, 2, 3], [-1, -2, -3]]);
  f.run([[4, 5], [-4, -5]]);
  assert.deepEqual(Array.from(f.packets[0].block), [-1, -2, -3, -4]);
  assert.equal(f.packets[0].time, 0);
  assert.equal(f.allocations(), 2);
  assert.throws(() => f.run([[6, 7, 8]]), /Selected capture channel is unavailable/);
  assert.equal(f.packets.length, 1);
});

test("reset clears old overflow while retaining drops before buffers return", () => {
  const f = fixture(1, 4, 1);
  f.run([[1, 2, 3, 4]]);
  f.run([[5, 6, 7, 8]]);
  f.processor.port.onmessage({ data: 7 });
  f.run([[9, 10, 11, 12]]);
  f.processor.port.onmessage({ data: f.packets[0].block });
  f.run([[13, 14, 15, 16]]);
  assert.equal(f.packets.length, 2);
  assert.equal(f.packets[1].epoch, 7);
  assert.equal(f.packets[1].time, 12 / 48_000);
  assert.equal(f.packets[1].droppedFrames, 4);
  assert.equal(f.allocations(), 1);
});
