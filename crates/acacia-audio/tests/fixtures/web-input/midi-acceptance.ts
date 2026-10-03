import assert from "node:assert/strict";
import { Browser, record } from "./browser";

const base = process.argv[2] ?? "http://127.0.0.1:4180";
const browser = new Browser(`acacia-midi-${process.pid}`, []);
try {
  await browser.run(["open", `${base}/midi.html`], ["snapshot", "-i"]);
  await browser.command(["wait", "--fn", "typeof globalThis.runMidiAcceptance === 'function'"]);
  const result = record(await browser.evaluate("globalThis.runMidiAcceptance()"));
  assert.equal(result.result, "passed");
  assert.deepEqual(await browser.pageErrors(), []);
  console.log(JSON.stringify(result));
} finally {
  await browser.close();
}
