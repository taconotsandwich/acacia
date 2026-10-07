import assert from "node:assert/strict";
import { Browser, record } from "./browser";

interface Packet {
  block: Float32Array;
  time: number;
  epoch: number;
  droppedFrames: number;
}

async function transferScenario() {
  const context = new AudioContext({ sampleRate: 48_000 });
  let node: AudioWorkletNode | undefined;
  let source: ConstantSourceNode | undefined;
  let started = false;
  const require = (condition: boolean, message: string) => {
    if (!condition) throw new Error(message);
  };
  const waitFor = async (condition: () => boolean) => {
    const deadline = performance.now() + 10_000;
    while (!condition()) {
      require(performance.now() < deadline, "worklet did not make progress");
      await new Promise(resolve => setTimeout(resolve, 20));
    }
  };
  try {
    await context.audioWorklet.addModule("/processor.js");
    node = new AudioWorkletNode(context, "acacia-capture", {
      channelCount: 2, channelCountMode: "explicit",
      processorOptions: { channels: 2, chunkFrames: 128, bufferCount: 3 },
    });
    const packets: Packet[] = [];
    let error = false;
    node.onprocessorerror = () => { error = true; };
    node.port.onmessage = (event: MessageEvent<Packet>) => packets.push(event.data);
    source = new ConstantSourceNode(context, { offset: 0.25 });
    source.connect(node);
    node.connect(context.destination);
    source.start();
    started = true;
    await context.resume();
    await waitFor(() => packets.length >= 3);
    const beforeStall = context.currentTime;
    await waitFor(() => context.currentTime >= beforeStall + 0.2);
    require(packets.length === 3, "unrecycled pool allocated more buffers");
    const kept = Array.from(packets[1].block);
    node.port.postMessage(packets[0].block, [packets[0].block.buffer]);
    require(packets[0].block.byteLength === 0, "recycling must detach the receiver buffer");
    await waitFor(() => packets.length >= 4);
    require(packets.length === 4, "one returned buffer must produce one packet");
    const resumed = packets[3];
    const missing = Math.round((resumed.time - packets[2].time) * context.sampleRate) - 128;
    require(missing > 0 && resumed.droppedFrames === missing, "gap must match the worklet clock");
    require(kept.every((value, index) => value === packets[1].block[index]), "held PCM was overwritten");
    require(resumed.block.length === 256 && resumed.block.every(value => value === 0.25), "recycled PCM changed");
    node.port.postMessage(7);
    for (const packet of packets.slice(1, 4)) {
      node.port.postMessage(packet.block, [packet.block.buffer]);
      require(packet.block.byteLength === 0, "every returned buffer must detach");
    }
    await waitFor(() => packets.length >= 7);
    require(packets.slice(4).every(packet => packet.epoch === 7), "old epoch survived the reset");
    require(packets[4].droppedFrames === 0, "reset carried a stale overflow count");
    const afterReset = context.currentTime;
    await waitFor(() => context.currentTime >= afterReset + 0.1);
    require(packets.length === 7, "pool grew after reuse and reset");
    node.port.postMessage("stop");
    node.port.postMessage(packets[4].block, [packets[4].block.buffer]);
    await waitFor(() => context.currentTime >= afterReset + 0.2);
    require(packets.length === 7 && !error, "stopped processor produced another packet or failed");
    return { boundedPackets: 3, resumedDroppedFrames: missing, recycledBuffers: 4, epoch: 7, stopped: true };
  } finally {
    if (started) source?.stop();
    source?.disconnect();
    node?.port.close();
    node?.disconnect();
    await context.close();
  }
}

const processor = Bun.file(new URL("../../../src/input/web/processor.js", import.meta.url));
const server = Bun.serve({
  port: 0, hostname: "127.0.0.1",
  fetch(request) {
    if (new URL(request.url).pathname === "/processor.js")
      return new Response(processor, { headers: { "content-type": "text/javascript" } });
    return new Response("<!doctype html><title>Capture transfer pool acceptance</title>", {
      headers: { "content-type": "text/html" },
    });
  },
});
const browser = new Browser(`acacia-capture-pool-${process.pid}`, ["--autoplay-policy=no-user-gesture-required"]);
try {
  await browser.command(["open", `http://127.0.0.1:${server.port}`]);
  const result = record(await browser.evaluate(`(${transferScenario.toString()})()`));
  assert.equal(result.boundedPackets, 3);
  assert.equal(result.recycledBuffers, 4);
  assert.equal(result.epoch, 7);
  assert.equal(result.stopped, true);
  assert.deepEqual(await browser.pageErrors(), []);
  console.log(JSON.stringify(result));
} finally {
  await browser.close();
  server.stop(true);
}
