import assert from "node:assert/strict";
import { Browser, number } from "./browser.ts";

const browser = new Browser(`acacia-input-mode-${process.pid}`, [
  "--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream",
]);
const timed = process.env.ACACIA_AUDIO_INPUT_TIMED === "1";
const api = "globalThis.audioAcceptance";
const read = `${api}.read()`;

async function mode(value: number): Promise<void> {
  await browser.evaluate(`${api}.setOutputMode(${value}); ${api}.tick()`);
  await browser.waitFor(`${read}.outputMode === ${value} && !${read}.outputModePending`);
}

try {
  await browser.run(["open", process.argv[2] ?? "http://127.0.0.1:4180"]);
  await browser.waitFor(`Boolean(${api})`);
  await browser.run(["click", "#start"]);
  await browser.waitFor(`${read}.captured > 1024 && ${read}.clockSamples > 1024`);
  for (let cycle = 0; cycle < 3; cycle++) {
    await mode(1);
    const paused = await browser.read();
    assert.equal(paused.capturing, true);
    assert.equal(paused.inputSuspended, true);
    for (let batch = 0; batch < 3; batch++)
      assert.equal(await browser.evaluate(`${api}.renderManual(4096).length`), 8192);
    if (timed) await browser.run(["wait", "150"]);
    else await browser.evaluate(`${api}.tick()`);
    const rendered = await browser.read();
    assert.equal(rendered.captured, paused.captured);
    assert.equal(rendered.clockSamples, number(paused.clockSamples) + 12288);
    assert.equal(rendered.lostNotices, paused.lostNotices);
    if (cycle === 0) {
      await browser.run(["click", "#start"]);
      await browser.waitFor(`String(${read}.startError).includes('manual rendering')`);
      assert.equal((await browser.read()).capturing, true);
    }
    await mode(0);
    await browser.run(["click", "#status"]);
    await browser.waitFor(`${read}.captured > ${number(paused.captured)} && !${read}.inputSuspended`);
    await browser.waitFor(`${read}.discontinuities > ${number(paused.discontinuities)}`);
  }
  await browser.evaluate(`${api}.end()`);
  await browser.waitFor(`${api}.contexts().every(context => context.state === 'closed')`);
  assert.deepEqual(await browser.pageErrors(), []);
  console.log("Manual input suspension scenarios passed");
} finally {
  await browser.close();
}
