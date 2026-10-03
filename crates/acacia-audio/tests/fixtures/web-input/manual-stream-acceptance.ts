import assert from "node:assert/strict";
import { Browser } from "./browser";

const browser = new Browser(`acacia-manual-stream-${process.pid}`, []);
const api = "globalThis.audioAcceptance";
try {
  await browser.run(["open", process.argv[2] ?? "http://127.0.0.1:4180"], ["snapshot", "-i"]);
  await browser.waitFor(`${api} !== undefined`);
  await browser.evaluate(`${api}.checkManualEncodedStream()`);
  await browser.evaluate(`${api}.end()`);
  await browser.waitFor(`${api}.contexts().every(context => context.state === 'closed')`);
  assert.deepEqual(await browser.pageErrors(), []);
  console.log("Manual encoded streaming matches buffered playback without game ticks");
} finally {
  await browser.close();
}
