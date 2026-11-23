import assert from "node:assert/strict";
import { Browser, number } from "./browser.ts";
import { nextTask, PATIENCE_MS } from "./wait.js";

const browser = new Browser(`acacia-output-mode-${process.pid}`, [
  "--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream",
]);
const timed = process.env.ACACIA_AUDIO_INPUT_TIMED === "1";
const api = "globalThis.audioAcceptance";
const read = `${api}.read()`;
const context = `${api}.outputContext()`;

async function mode(value: number): Promise<void> {
  await browser.evaluate(`${api}.setOutputMode(${value}); ${api}.tick()`);
  await browser.waitFor(`${read}.outputMode === ${value} && !${read}.outputModePending`);
}

async function render(frames: number): Promise<number[]> {
  const output = await browser.evaluate(`Array.from(${api}.renderManual(${frames}))`);
  assert(Array.isArray(output));
  return output.map(number);
}

try {
  await browser.run(["open", process.argv[2] ?? "http://127.0.0.1:4180"], ["click", "#stop"]);
  await browser.waitFor(`${read}.clockSamples > 2048`);
  await browser.evaluate(`${api}.startOutputTone()`);
  // The tone plays once the mixer has rendered past its start; a mode switch
  // before then can leave the manual render silent.
  const toneStart = number((await browser.read()).clockSamples);
  await browser.waitFor(`${read}.clockSamples > ${toneStart + 4800}`);
  for (let cycle = 0; cycle < 3; cycle++) {
    await mode(1);
    await browser.waitFor(`${context}.state === 'closed'`);
    assert.equal((await browser.read()).outputId, null);
    assert.equal((await browser.read()).selectionSupported, false);
    const before = number((await browser.read()).clockSamples);
    if (timed) await browser.run(["wait", "150"]);
    else await browser.evaluate(`${api}.tick()`);
    assert.equal((await browser.read()).clockSamples, before);
    const samples = await render(137);
    assert.equal(samples.length, 274);
    assert(samples.some(sample => Math.abs(sample) > 0.1));
    for (let index = 0; index < samples.length; index += 2)
      assert(Math.abs(samples[index + 1] - samples[index] * 0.25) < 1e-6);
    assert.equal((await browser.read()).clockSamples, before + 137);
    await browser.evaluate(`${api}.pauseMixer(true)`);
    assert((await render(79)).every(sample => sample === 0));
    assert.equal((await browser.read()).clockSamples, before + 137);
    await browser.evaluate(`${api}.pauseMixer(false)`);
    await mode(0);
    await browser.run(["click", "#stop"]);
    await browser.waitFor(`${read}.clockSamples > ${before + 137}`);
  }

  // An old sink promise must not overwrite mode/format after context retirement.
  await browser.evaluate(`(() => {
    ${context}.setSinkId = () => new Promise((_, reject) => { globalThis.rejectRetiredSink = reject; });
    ${api}.switchOutput('webaudio:held'); ${api}.tick();
  })()`);
  await browser.waitFor("typeof globalThis.rejectRetiredSink === 'function'");
  await mode(1);
  const failures = (await browser.read()).outputFailed;
  await browser.evaluate(`(async () => {
    globalThis.rejectRetiredSink(new DOMException('retired request', 'NotAllowedError'));
    // The next task follows the retired promise's rejection handlers.
    await (${nextTask.toString()})(${PATIENCE_MS});
    ${api}.tick();
  })()`);
  if (timed) await browser.run(["wait", "150"]);
  assert.equal((await browser.read()).outputId, null);
  assert.equal((await browser.read()).outputFailed, failures);

  await browser.evaluate(`${api}.failContextCreation(true); ${api}.setOutputMode(0); ${api}.tick()`);
  await browser.waitFor(`!${read}.outputModePending && ${read}.outputFailed > ${failures}`);
  assert.equal((await browser.read()).outputMode, 1);
  assert((await render(1024)).some(sample => Math.abs(sample) > 0.1));
  await browser.evaluate(`${api}.failContextCreation(false); ${api}.end(); ${api}.start(undefined, true)`);
  assert.equal((await browser.read()).outputMode, 1);
  assert.equal((await browser.read()).clockSamples, 0);
  assert.equal(await browser.evaluate(`${api}.contexts().filter(context => context.state !== 'closed').length`), 0);
  await browser.evaluate(`${api}.startOutputTone()`);
  assert((await render(137)).some(sample => Math.abs(sample) > 0.1));
  await mode(0);
  await browser.run(["click", "#stop"]);
  await browser.waitFor(`${read}.clockSamples > 137`);
  await mode(1);
  await browser.evaluate(`${api}.end()`);
  await browser.waitFor(`${api}.contexts().every(context => context.state === 'closed')`);
  assert.deepEqual(await browser.pageErrors(), []);
  console.log("Runtime output mode scenarios passed");
} finally {
  await browser.close();
}
