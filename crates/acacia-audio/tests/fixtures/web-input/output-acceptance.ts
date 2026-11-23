import assert from "node:assert/strict";
import { Browser, number, record } from "./browser.ts";

const timed = process.env.ACACIA_AUDIO_INPUT_TIMED === "1";
const base = process.argv[2] ?? "http://127.0.0.1:4180";
const worklet = process.argv.includes("--worklet");
const browser = new Browser(`acacia-output-${process.pid}`, []);
const api = "globalThis.audioAcceptance";
const observer = "globalThis.outputAcceptance";
const context = `${api}.outputContext()`;
const read = `${api}.read()`;

async function stopAndCheck(scenario: string): Promise<void> {
  console.log(`Stopping output after ${scenario}`);
  const wasClosed = await browser.evaluate(`${context}.state === 'closed'`);
  const observed = `${observer}.worklets.filter(entry => entry.node.context === ${context})`;
  await browser.evaluate(`${api}.end()`);
  await browser.waitFor(`${context}.state === 'closed'`);
  if (worklet) {
    await browser.waitFor(`${observed}.every(entry => entry.portClosed)`);
    if (!wasClosed) {
      await browser.waitFor(`${observed}.every(entry => entry.messages.includes('stopped'))`);
    }
  }
  const after = await browser.evaluate(`${context}.currentTime`);
  if (timed) await browser.run(["wait", "150"]);
  if (timed) assert.equal(await browser.evaluate(`${context}.currentTime`), after);
  assert.equal(await browser.evaluate(`${context}.state`), "closed");
}

try {
  const mainThread = process.argv.includes("--fallback") ? "&mainThread" : "";
  await browser.run(["open", `${base}/?observeOutput${mainThread}`]);
  await browser.waitFor(`Boolean(${api})`);
  await browser.run(["click", "#stop"]);
  await browser.evaluate(`${api}.startOutputTone()`);
  await browser.waitFor(`${read}.clockSamples > 4800`);
  await browser.waitFor(`${observer}.levels(${context})[0] > 0.2`);
  const fullWindow = number(await browser.evaluate(`${observer}.nextWindowFrame(${context})`));
  await browser.waitFor(`${context}.currentTime * ${context}.sampleRate >= ${fullWindow}`);
  const levels = await browser.evaluate(`${observer}.levels(${context})`);
  assert(Array.isArray(levels));
  // The default centre pan applies another 1/sqrt(2) gain to each channel.
  assert(Math.abs(number(levels[0]) - 0.25) < 0.03, `left RMS ${levels}`);
  assert(Math.abs(number(levels[1]) / number(levels[0]) - 0.25) < 0.02, `channel order ${levels}`);
  assert.equal(await browser.evaluate(`${observer}.worklets.length > 0`), worklet);
  await browser.evaluate(`${api}.suspendOutput()`);
  await browser.waitFor(`${read}.sessionState === 2`);
  const paused = await browser.read();
  if (timed) await browser.run(["wait", "150"]);
  if (timed) assert.equal((await browser.read()).clockSamples, paused.clockSamples);
  await browser.evaluate(`${api}.resumeOutput()`);
  await browser.waitFor(`${read}.clockSamples > ${number(paused.clockSamples)}`);
  await stopAndCheck("playback");

  // Repeat shutdown while suspended and after the host has closed the context.
  for (const action of ["suspend", "close"]) {
    await browser.evaluate(`${api}.start()`);
    await browser.run(["click", "#stop"]);
    await browser.waitFor(`${read}.clockSamples > 2048`);
    await browser.evaluate(`${context}.${action}()`);
    await stopAndCheck(action);
  }

  if (worklet) {
    // Startup failures must settle both readiness and teardown without leaving
    // an unhandled rejection or a live context behind.
    for (const failure of ["module", "constructor"]) {
      await browser.evaluate(failure === "module" ? `(() => {
        const add = AudioWorklet.prototype.addModule;
        AudioWorklet.prototype.addModule = function() {
          AudioWorklet.prototype.addModule = add;
          return Promise.reject(new Error('injected module failure'));
        };
        ${api}.start();
      })()` : `(() => {
        const Node = globalThis.AudioWorkletNode;
        globalThis.AudioWorkletNode = class extends Node {
          constructor() {
            globalThis.AudioWorkletNode = Node;
            throw new Error('injected node constructor failure');
          }
        };
        ${api}.start();
      })()`);
      await browser.waitFor(`${context}.state === 'closed'`);
      await browser.evaluate(`${api}.end()`);
    }

    // Cancel before addModule settles: no callback may outlive the owner.
    await browser.evaluate(`(() => {
      const add = AudioWorklet.prototype.addModule;
      globalThis.releaseModule = undefined;
      AudioWorklet.prototype.addModule = function(url, options) {
        AudioWorklet.prototype.addModule = add;
        return new Promise(resolve => { globalThis.releaseModule = () => resolve(add.call(this, url, options)); });
      };
      ${api}.start();
    })()`);
    await browser.waitFor("typeof globalThis.releaseModule === 'function'");
    await browser.evaluate(`${api}.end()`);
    await browser.evaluate("globalThis.releaseModule()");
    await browser.waitFor(`${context}.state === 'closed'`);

    // A genuine processor exception must retire the context, even though its
    // constructor succeeded and the PCM callback allocation was lent to it.
    await browser.evaluate(`(() => {
      const add = AudioWorklet.prototype.addModule;
      AudioWorklet.prototype.addModule = async function(url, options) {
        AudioWorklet.prototype.addModule = add;
        const source = (await (await fetch(url)).text()).replace(
          'process(_inputs, outputs) {', 'process(_inputs, outputs) { throw new Error("injected processor failure");'
        );
        const replacement = URL.createObjectURL(new Blob([source], { type: 'text/javascript' }));
        try { return await add.call(this, replacement, options); }
        finally { URL.revokeObjectURL(replacement); }
      };
      ${api}.start(); ${api}.resumeOutput();
    })()`);
    await browser.waitFor(`${context}.state === 'closed'`);
    await browser.waitFor(`${observer}.worklets.at(-1).messages.includes('stopped')`);
    await browser.evaluate(`${api}.end()`);
  }

  // A fresh owner must still work after every teardown above.
  await browser.evaluate(`${api}.start()`);
  await browser.run(["click", "#stop"]);
  await browser.evaluate(`${api}.startOutputTone()`);
  await browser.waitFor(`${observer}.levels(${context})[0] > 0.2`);
  await browser.evaluate(`${api}.end()`);
  await browser.waitFor(`${api}.contexts().every(context => context.state === 'closed')`);
  const errors = await browser.pageErrors();
  assert.deepEqual(errors, []);
  console.log(JSON.stringify({ worklet, levels, state: record(await browser.read()) }));
} finally {
  await browser.close();
}
