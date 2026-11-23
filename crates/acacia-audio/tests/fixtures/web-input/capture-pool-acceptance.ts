import assert from "node:assert/strict";
import { Browser, record } from "./browser.ts";
import { waitFor as sharedWaitFor, PATIENCE_MS } from "./wait.js";

interface Packet {
  block: Float32Array;
  time: number;
  epoch: number;
  droppedFrames: number;
}

async function transferScenario(waitFor: typeof sharedWaitFor) {
  const context = new AudioContext({ sampleRate: 48_000 });
  let node: AudioWorkletNode | undefined;
  let source: ConstantSourceNode | undefined;
  let started = false;
  const require = (condition: boolean, message: string) => {
    if (!condition) throw new Error(message);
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
    await waitFor("worklet did not make progress", () => packets.length >= 3);
    const beforeStall = context.currentTime;
    await waitFor("worklet did not make progress", () => context.currentTime >= beforeStall + 0.2);
    require(packets.length === 3, "unrecycled pool allocated more buffers");
    const kept = Array.from(packets[1].block);
    node.port.postMessage(packets[0].block, [packets[0].block.buffer]);
    require(packets[0].block.byteLength === 0, "recycling must detach the receiver buffer");
    await waitFor("worklet did not make progress", () => packets.length >= 4);
    require(packets.length === 4, "one returned buffer must produce one packet");
    const resumed = packets[3];
    const missing = Math.round((resumed.time - packets[2].time) * context.sampleRate) - 128;
    require(missing > 0 && resumed.droppedFrames === missing, "gap must match the worklet clock");
    require(kept.every((value, index) => value === packets[1].block[index]), "held PCM was overwritten");
    require(resumed.block.length === 256 && resumed.block.every(value => value === 0.25), "recycled PCM changed");
    const resetAt = context.currentTime;
    node.port.postMessage(7);
    for (const packet of packets.slice(1, 4)) {
      node.port.postMessage(packet.block, [packet.block.buffer]);
      require(packet.block.byteLength === 0, "every returned buffer must detach");
    }
    await waitFor("worklet did not make progress", () => packets.length >= 7);
    require(packets.slice(4).every(packet => packet.epoch === 7), "old epoch survived the reset");
    const resetGap = Math.round((packets[4].time - resetAt) * context.sampleRate);
    require(
      Number.isSafeInteger(packets[4].droppedFrames) &&
      packets[4].droppedFrames >= 0 && packets[4].droppedFrames <= resetGap,
      "reset reported " + packets[4].droppedFrames + " dropped frames across " + resetGap + " frames since the request",
    );
    const afterReset = context.currentTime;
    await waitFor("worklet did not make progress", () => context.currentTime >= afterReset + 0.1);
    require(packets.length === 7, "pool grew after reuse and reset");
    node.port.postMessage("stop");
    node.port.postMessage(packets[4].block, [packets[4].block.buffer]);
    await waitFor("worklet did not make progress", () => context.currentTime >= afterReset + 0.2);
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

const url = process.argv[2] ?? "http://127.0.0.1:4180";
const browser = new Browser(`acacia-capture-pool-${process.pid}`, ["--autoplay-policy=no-user-gesture-required"]);
try {
  await browser.command(["open", `${url}/capture-pool.html`]);
  const result = record(await browser.evaluate(`(async () => { const PATIENCE_MS = ${PATIENCE_MS}; const waitFor = ${sharedWaitFor.toString()}; return (${transferScenario.toString()})(waitFor); })()`));
  assert.equal(result.boundedPackets, 3);
  assert.equal(result.recycledBuffers, 4);
  assert.equal(result.epoch, 7);
  assert.equal(result.stopped, true);
  assert.deepEqual(await browser.pageErrors(), []);
  console.log(JSON.stringify(result));
} finally {
  await browser.close();
}
