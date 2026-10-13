import { expect, test } from "bun:test";
import { runInNewContext } from "node:vm";

const source = await Bun.file(new URL("../../../src/input/web/processor.js", import.meta.url)).text();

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
          expect(transfer).toEqual([packet.block.buffer]);
          packets.push(packet);
        },
      };
    },
    registerProcessor(name: string, constructor: Constructor) {
      expect(name).toBe("acacia-capture");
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
  expect(f.allocations()).toBe(3);
  expect(f.packets).toHaveLength(3);
  for (let i = 0; i < 3; i++) {
    expect(Array.from(f.packets[i].block)).toEqual(Array(8).fill(i));
    expect(f.packets[i].time).toBe(i * 4 / 48_000);
  }
  f.processor.port.onmessage({ data: f.packets[0].block });
  f.run([[99, 98, 97, 96]]);
  expect(f.allocations()).toBe(3);
  expect(f.packets).toHaveLength(4);
  expect(f.packets[3].droppedFrames).toBe(28);
  expect(f.packets[3].time).toBe(40 / 48_000);
  expect(Array.from(f.packets[3].block)).toEqual([99, 99, 98, 98, 97, 97, 96, 96]);
  f.processor.port.onmessage({ data: "stop" });
  expect(f.closed()).toBe(true);
  expect(f.run([[1, 1, 1, 1]])).toBe(false);
  expect(f.packets).toHaveLength(4);
});

test("partial chunks preserve order and a new epoch discards only the old partial chunk", () => {
  const f = fixture(2, 4, 2);
  f.run([[1, 2, 3], [11, 12, 13]]);
  expect(f.packets).toHaveLength(0);
  f.run([[4, 5], [14, 15]]);
  expect(Array.from(f.packets[0].block)).toEqual([1, 11, 2, 12, 3, 13, 4, 14]);
  expect(f.packets[0].time).toBe(0);
  f.processor.port.onmessage({ data: 1 });
  f.run([[6, 7, 8, 9], [16, 17, 18, 19]]);
  expect(Array.from(f.packets[1].block)).toEqual([6, 16, 7, 17, 8, 18, 9, 19]);
  expect(f.packets[1].epoch).toBe(1);
  expect(f.packets[1].time).toBe(5 / 48_000);
  expect(f.packets[1].droppedFrames).toBe(0);
  expect(f.allocations()).toBe(2);
});

test("exhaustion within a quantum counts the tail and reports each gap once", () => {
  const f = fixture(1, 3, 2);
  f.run([[1, 2, 3, 4, 5, 6, 7, 8]]);
  expect(f.packets).toHaveLength(2);
  f.run([[9, 10, 11, 12]]);
  f.processor.port.onmessage({ data: f.packets[0].block });
  f.run([[13, 14, 15, 16, 17]]);
  expect(f.packets[2].droppedFrames).toBe(6);
  expect(f.packets[2].time).toBe(12 / 48_000);
  expect(Array.from(f.packets[2].block)).toEqual([13, 14, 15]);
  f.processor.port.onmessage({ data: f.packets[1].block });
  f.run([[18, 19, 20]]);
  expect(f.packets[3].droppedFrames).toBe(2);
  expect(f.packets[3].time).toBe(17 / 48_000);
  expect(Array.from(f.packets[3].block)).toEqual([18, 19, 20]);
  expect(f.allocations()).toBe(2);
});

test("channel selection emits mono without averaging or substituting a missing channel", () => {
  const f = fixture(1, 4, 2, 1);
  f.run([[1, 2, 3], [-1, -2, -3]]);
  f.run([[4, 5], [-4, -5]]);
  expect(Array.from(f.packets[0].block)).toEqual([-1, -2, -3, -4]);
  expect(f.packets[0].time).toBe(0);
  expect(f.allocations()).toBe(2);
  expect(() => f.run([[6, 7, 8]])).toThrow("Selected capture channel is unavailable");
  expect(f.packets).toHaveLength(1);
});
