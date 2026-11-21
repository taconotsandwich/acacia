import assert from "node:assert/strict";
import { Browser, number, record } from "./browser.ts";

const base = process.argv[2] ?? "http://127.0.0.1:4180";
const browser = new Browser(`acacia-output-selection-${process.pid}`, [
  "--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream",
]);
const api = "globalThis.audioAcceptance";
const context = `${api}.outputContext()`;
const read = `${api}.read()`;

async function request(device: string | null): Promise<void> {
  await browser.evaluate(`${api}.switchOutput(${JSON.stringify(device)}); ${api}.tick()`);
}

async function end(): Promise<void> {
  await browser.evaluate(`${api}.end()`);
  await browser.waitFor(`${context}.state === 'closed'`);
}

try {
  await browser.run(["open", base], ["click", "#stop"]);
  await browser.waitFor(`Boolean(${api}) && ${read}.clockSamples > 2048`);
  assert.equal(await browser.evaluate(`typeof ${context}.setSinkId`), "function");
  assert.equal((await browser.read()).selectionSupported, true);
  assert.equal((await browser.read()).outputId, "");
  const outputs = await browser.evaluate(`(async () => {
    const stream = await navigator.mediaDevices.getUserMedia({audio: true});
    stream.getTracks().forEach(track => track.stop());
    ${api}.refreshDevices();
    return (await navigator.mediaDevices.enumerateDevices()).filter(device => device.kind === 'audiooutput')
      .map(device => ({ id: device.deviceId, name: device.label }));
  })()`);
  assert(Array.isArray(outputs) && outputs.length > 0);
  const selected = record(outputs.find(entry => record(entry).id !== "default") ?? outputs[0]);
  assert(typeof selected.id === "string" && selected.id.length > 0);
  const rawId = selected.id;
  selected.id = `webaudio:${rawId}`;
  await browser.waitFor(`${read}.deviceGeneration > 0`);
  await request(selected.id);
  await browser.waitFor(`${read}.outputChanged === 1`);
  assert.equal((await browser.read()).outputId, selected.id);
  assert.equal((await browser.read()).outputName, selected.name);
  assert.equal(await browser.evaluate(`${context}.sinkId`), rawId);

  // A real browser rejection retains the selected output and keeps rendering.
  const before = await browser.read();
  await request("webaudio:acacia-missing-output-device");
  await browser.waitFor(`${read}.outputFailed === 1`);
  assert.equal((await browser.read()).outputId, selected.id);
  assert.match(String((await browser.read()).outputError), /NotFoundError|NotAllowedError/);
  await browser.waitFor(`${read}.clockSamples > ${number(before.clockSamples)}`);

  // Hold the browser promises while making several requests. Only one operation
  // may run at a time, and the final queued target must replace intermediate ones.
  await browser.evaluate(`(() => {
    const context = ${context};
    const native = context.setSinkId.bind(context);
    globalThis.selectionCalls = [];
    globalThis.selectionPending = [];
    globalThis.selectionSettled = 0;
    context.setSinkId = function(id) {
      globalThis.selectionCalls.push(id);
      return new Promise((resolve, reject) => globalThis.selectionPending.push({
        finish: () => native(id).then(resolve, reject),
        fail: () => reject(new DOMException('injected selection denial', 'NotAllowedError')),
      })).finally(() => { globalThis.selectionSettled += 1; });
    };
    ${api}.switchOutput(null); ${api}.tick();
  })()`);
  await browser.waitFor("globalThis.selectionPending.length === 1");
  assert.equal((await browser.read()).outputChanged, 1);
  assert.equal((await browser.read()).outputId, selected.id);
  await request("webaudio:acacia-superseded-output");
  await request(selected.id);
  assert.deepEqual(await browser.evaluate("globalThis.selectionCalls"), [""]);
  await browser.evaluate("globalThis.selectionPending[0].finish()");
  await browser.waitFor("globalThis.selectionPending.length === 2");
  await browser.waitFor(`${read}.outputChanged === 2`);
  assert.equal((await browser.read()).outputId, "");
  assert.deepEqual(await browser.evaluate("globalThis.selectionCalls"), ["", rawId]);
  await browser.evaluate("globalThis.selectionPending[1].finish()");
  await browser.waitFor(`${read}.outputChanged === 3`);
  assert.equal((await browser.read()).outputId, selected.id);
  assert.equal((await browser.read()).outputError, null);

  // Suspension is preserved by a selection; it does not resume playback.
  await browser.evaluate(`${api}.suspendOutput()`);
  await browser.waitFor(`${read}.sessionState === 2`);
  await request(null);
  await browser.waitFor("globalThis.selectionPending.length === 3");
  await browser.evaluate("globalThis.selectionPending[2].finish()");
  await browser.waitFor(`${read}.outputChanged === 4`);
  assert.equal(await browser.evaluate(`${context}.state`), "suspended");

  // Reuse the physical output in a new renderer generation. An in-flight old
  // request can finish, but its notice and its queued successor must not leak.
  await request(selected.id);
  await browser.waitFor("globalThis.selectionPending.length === 4");
  await request("webaudio:acacia-retired-pending-request");
  await browser.evaluate(`${api}.replaceRuntime()`);
  await browser.evaluate("globalThis.selectionPending[3].finish()");
  await browser.waitFor(`${read}.outputId === ${JSON.stringify(selected.id)}`);
  assert.equal((await browser.read()).outputChanged, 0);
  assert.equal((await browser.read()).outputFailed, 0);
  assert.equal(await browser.evaluate("globalThis.selectionCalls.length"), 4);
  // The latest failure must retain the physical result from that old operation.
  await request(null);
  await browser.waitFor("globalThis.selectionPending.length === 5");
  await browser.evaluate("globalThis.selectionPending[4].fail()");
  await browser.waitFor(`${read}.outputFailed === 1`);
  assert.equal((await browser.read()).outputId, selected.id);

  // Retire an output with an operation still pending. Its rejected completion
  // must not report a failure against a fresh application or retain its context.
  await request(selected.id);
  await browser.waitFor("globalThis.selectionPending.length === 6");
  await end();
  await browser.evaluate(`${api}.start()`);
  await browser.evaluate("globalThis.selectionPending[5].fail()");
  await browser.waitFor("globalThis.selectionSettled === 6");
  await browser.evaluate(`${api}.tick()`);
  assert.equal((await browser.read()).outputChanged, 0);
  assert.equal((await browser.read()).outputFailed, 0);
  assert.equal((await browser.read()).outputError, null);
  await end();

  // Configured startup uses the same asynchronous result path, including errors.
  await browser.evaluate(`${api}.start(${JSON.stringify(selected.id)})`);
  await browser.waitFor(`${read}.outputChanged === 1`);
  assert.equal((await browser.read()).outputId, selected.id);
  await end();
  await browser.evaluate(`${api}.start('webaudio:acacia-missing-startup-output')`);
  await browser.waitFor(`${read}.outputFailed === 1`);
  assert.equal((await browser.read()).outputId, "");
  assert.match(String((await browser.read()).outputError), /acacia-missing-startup-output/);
  await end();

  // A browser without selection support reports it and refuses the public call.
  await browser.evaluate(`(() => {
    globalThis.savedSinkMethod = AudioContext.prototype.setSinkId;
    AudioContext.prototype.setSinkId = undefined;
    ${api}.start();
  })()`);
  assert.equal((await browser.read()).selectionSupported, false);
  const refused = await browser.evaluate(`(() => {
    try { ${api}.switchOutput(null); return null; } catch (error) { return String(error); }
  })()`);
  assert.match(String(refused), /not supported/);
  assert.equal((await browser.read()).outputChanged, 0);
  await end();
  await browser.evaluate("AudioContext.prototype.setSinkId = globalThis.savedSinkMethod");
  assert.deepEqual(await browser.pageErrors(), []);
  console.log(JSON.stringify({ selected, outputs, result: "output selection scenarios passed" }));
} finally {
  await browser.close();
}
