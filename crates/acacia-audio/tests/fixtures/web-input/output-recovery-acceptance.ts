import assert from "node:assert/strict";
import { Browser, number, record } from "./browser.ts";
import { retiredWorkerFailure } from "./output-worker-acceptance.ts";

const timed = process.env.ACACIA_AUDIO_INPUT_TIMED === "1";
const base = process.argv[2] ?? "http://127.0.0.1:4180";
const worklet = process.argv.includes("--worklet");
const browser = new Browser(`acacia-output-recovery-${process.pid}`, [
  "--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream",
]);
const api = "globalThis.audioAcceptance";
const context = `${api}.outputContext()`;
const read = `${api}.read()`;
const observer = "globalThis.outputAcceptance";

async function lose(): Promise<Record<string, unknown>> {
  const before = await browser.read();
  await browser.evaluate(`globalThis.retiredContext = ${context}; ${context}.close()`);
  await browser.waitFor(`(() => {
    const state = ${read};
    return state.sessionState === 2 && state.outputId === null &&
      state.outputFailed === ${number(before.outputFailed) + 1} && state.outputHasError;
  })()`);
  const lost = await browser.read();
  assert.equal(lost.outputFailed, number(before.outputFailed) + 1);
  assert.equal(lost.outputHasError, true);
  if (timed) await browser.run(["wait", "150"]);
  if (timed) assert.equal((await browser.read()).clockSamples, lost.clockSamples);
  assert.equal((await browser.read()).outputFailed, lost.outputFailed);
  return lost;
}

async function recover(): Promise<void> {
  const before = await browser.read();
  await browser.evaluate(`${api}.resumeOutput()`);
  await browser.waitFor(`(() => {
    const state = ${read};
    return state.sessionState === 0 && state.outputId !== null &&
      state.outputChanged === ${number(before.outputChanged) + 1} &&
      !state.outputHasError && state.outputError === null;
  })()`);
  assert.equal(await browser.evaluate(`${context} !== globalThis.retiredContext`), true);
  assert.equal(await browser.evaluate("globalThis.retiredContext.state"), "closed");
  assert.equal((await browser.read()).outputHasError, false);
}

async function tone(): Promise<void> {
  await browser.waitFor(`${observer}.levels(${context})[0] > 0.1`);
  const fullWindow = number(await browser.evaluate(`${observer}.nextWindowFrame(${context})`));
  await browser.waitFor(`${context}.currentTime * ${context}.sampleRate >= ${fullWindow}`);
  const levels = await browser.evaluate(`${observer}.levels(${context})`);
  assert(Array.isArray(levels));
  assert(Math.abs(number(levels[0]) - 0.125) < 0.02, `preserved master gain: ${levels}`);
  assert(Math.abs(number(levels[1]) / number(levels[0]) - 0.25) < 0.02, `stereo order: ${levels}`);
}

async function holdSelection(): Promise<void> {
  await browser.evaluate(`(() => {
    const native = AudioContext.prototype.setSinkId;
    globalThis.releaseSelection = null;
    globalThis.rejectSelection = null;
    globalThis.selectionSettled = false;
    AudioContext.prototype.setSinkId = function(id) {
      AudioContext.prototype.setSinkId = native;
      return new Promise((resolve, reject) => {
        globalThis.releaseSelection = () => native.call(this, id).then(resolve, reject);
        globalThis.rejectSelection = () => reject(new DOMException('injected recovery sink failure', 'NotFoundError'));
      }).finally(() => { globalThis.selectionSettled = true; });
    };
  })()`);
}

try {
  const fallback = process.argv.includes("--fallback") ? "&mainThread" : "";
  await browser.run(["open", `${base}/?observeOutput${fallback}`], ["click", "#stop"]);
  await browser.waitFor(`Boolean(${api}) && ${read}.clockSamples > 2048`);
  await browser.evaluate(`${api}.startOutputTone(); ${api}.setMasterVolume(0.5)`);
  await tone();

  // Neither the voice nor mixer gain is recreated between losses.
  for (let attempt = 0; attempt < 2; attempt += 1) {
    const lost = await lose();
    await recover();
    await browser.waitFor(`${read}.clockSamples > ${number(lost.clockSamples)}`);
    assert.equal((await browser.read()).clockRate, lost.clockRate);
    assert.equal((await browser.read()).outputChanged, attempt + 1);
    assert.equal((await browser.read()).outputError, null);
    await tone();
  }

  await browser.evaluate(`${api}.pauseMixer(true)`);
  const paused = await lose();
  await recover();
  assert.equal((await browser.read()).paused, true);
  if (timed) await browser.run(["wait", "150"]);
  if (timed) assert.equal((await browser.read()).clockSamples, paused.clockSamples);
  await browser.evaluate(`${api}.pauseMixer(false)`);
  await tone();

  // A public resume called before the observer sees the closure also recovers.
  const immediate = await browser.read();
  await browser.evaluate(`(async () => {
    await ${context}.close(); ${api}.resumeOutput();
  })()`);
  await browser.waitFor(`${read}.outputChanged > ${number(immediate.outputChanged)}`);
  await tone();

  // A synchronous creation failure keeps the prior failure visible and retryable.
  await lose();
  const creationError = await browser.evaluate(`(() => {
    ${api}.failContextCreation(true);
    try { ${api}.resumeOutput(); return null; }
    catch (error) { return String(error); }
    finally { ${api}.failContextCreation(false); }
  })()`);
  assert.match(String(creationError), /injected recovery constructor failure/);
  await browser.waitFor(`${read}.outputError?.includes('injected recovery constructor failure')`);
  await recover();
  await tone();

  // Restore the actual browser-selected sink before admitting prepared PCM.
  const outputs = await browser.evaluate(`(async () => {
    const stream = await navigator.mediaDevices.getUserMedia({audio: true});
    stream.getTracks().forEach(track => track.stop());
    ${api}.refreshDevices();
    return (await navigator.mediaDevices.enumerateDevices()).filter(device => device.kind === 'audiooutput')
      .map(device => ({ id: device.deviceId, name: device.label }));
  })()`);
  assert(Array.isArray(outputs) && outputs.length > 0);
  const selected = record(outputs.find(entry => record(entry).id !== "default") ?? outputs[0]);
  assert(typeof selected.id === "string");
  const rawId = selected.id;
  selected.id = `webaudio:${rawId}`;
  await browser.waitFor(`${read}.deviceGeneration > 0`);
  await browser.evaluate(`${api}.switchOutput(${JSON.stringify(selected.id)})`);
  await browser.waitFor(`${read}.outputId === ${JSON.stringify(selected.id)}`);
  const lost = await lose();
  await holdSelection();
  await browser.evaluate(`${api}.resumeOutput()`);
  await browser.waitFor("typeof globalThis.releaseSelection === 'function'");
  if (timed) await browser.run(["wait", "150"]);
  assert.equal((await browser.read()).sessionState, 3);
  if (timed) assert.equal((await browser.read()).clockSamples, lost.clockSamples);
  assert.equal((await browser.read()).outputId, null);
  assert.equal((await browser.read()).outputChanged, lost.outputChanged);
  await browser.evaluate("globalThis.releaseSelection()");
  await browser.waitFor(`${read}.sessionState === 0 && ${read}.outputId === ${JSON.stringify(selected.id)}`);
  assert.equal(await browser.evaluate(`${context}.sinkId`), rawId);
  assert.equal((await browser.read()).outputName, selected.name);
  await tone();

  // A retired setSinkId promise cannot overwrite the replacement's metadata.
  await holdSelection();
  await browser.evaluate(`${api}.switchOutput(null)`);
  await browser.waitFor("typeof globalThis.rejectSelection === 'function'");
  await lose();
  await recover();
  assert.equal((await browser.read()).outputId, selected.id);
  const recovered = await browser.read();
  await browser.evaluate("globalThis.rejectSelection()");
  await browser.waitFor("globalThis.selectionSettled");
  await browser.evaluate(`${api}.tick()`);
  if (timed) await browser.run(["wait", "150"]);
  assert.equal((await browser.read()).outputFailed, recovered.outputFailed);
  assert.equal((await browser.read()).outputError, null);
  assert.equal((await browser.read()).outputId, selected.id);

  // A missing prior sink reports failure and the real default fallback.
  const missing = await lose();
  await holdSelection();
  await browser.evaluate(`${api}.resumeOutput()`);
  await browser.waitFor("typeof globalThis.rejectSelection === 'function'");
  await browser.evaluate("globalThis.rejectSelection()");
  await browser.waitFor(`(() => {
    const state = ${read};
    return state.sessionState === 0 && state.outputId === '' &&
      state.outputFailed === ${number(missing.outputFailed) + 1} &&
      state.outputError?.includes('injected recovery sink failure');
  })()`);
  assert.equal((await browser.read()).outputFailed, number(missing.outputFailed) + 1);
  assert.match(String((await browser.read()).outputError), /injected recovery sink failure/);
  await tone();

  // Default-device recovery does not require output-selection support.
  await browser.evaluate(`(() => {
    globalThis.savedSinkMethod = AudioContext.prototype.setSinkId;
    AudioContext.prototype.setSinkId = undefined;
  })()`);
  await lose();
  await recover();
  assert.equal((await browser.read()).selectionSupported, false);
  await tone();
  await browser.evaluate("AudioContext.prototype.setSinkId = globalThis.savedSinkMethod");

  if (worklet) {
    // Async startup failure is recoverable without replacing the voice/renderer.
    for (const failure of ["module", "processor"]) {
      const lost = await lose();
      await browser.evaluate(`(() => {
        const add = AudioWorklet.prototype.addModule;
        AudioWorklet.prototype.addModule = async function(url, options) {
          AudioWorklet.prototype.addModule = add;
          if (${JSON.stringify(failure)} === 'module') throw new Error('injected recovery module failure');
          const source = (await (await fetch(url)).text()).replace(
            'process(_inputs, outputs) {', 'process(_inputs, outputs) { throw new Error("injected recovery processor failure");'
          );
          const replacement = URL.createObjectURL(new Blob([source], { type: 'text/javascript' }));
          try { return await add.call(this, replacement, options); }
          finally { URL.revokeObjectURL(replacement); }
        };
        ${api}.resumeOutput();
      })()`);
      await browser.waitFor(`(() => {
        const state = ${read};
        return state.sessionState === 2 && ${context}.state === 'closed' &&
          state.outputFailed === ${number(lost.outputFailed) + 1} && state.outputHasError;
      })()`);
      await recover();
      await tone();
    }
  }

  const result = await browser.read();
  await browser.evaluate(`${api}.end()`);
  await browser.waitFor(`${api}.contexts().every(context => context.state === 'closed')`);
  if (worklet) {
    await browser.waitFor(`${observer}.worklets.every(entry => entry.portClosed)`);
    await browser.waitFor(`${observer}.worklets.at(-1).messages.includes('stopped')`);
    await retiredWorkerFailure(browser);
  }
  assert.deepEqual(await browser.pageErrors(), []);
  console.log(JSON.stringify({ worklet, result }));
} finally {
  await browser.close();
}
