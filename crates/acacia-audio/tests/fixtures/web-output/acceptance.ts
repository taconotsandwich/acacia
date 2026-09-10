import assert from "node:assert/strict";

const url = process.argv[2] ?? "http://127.0.0.1:4179";
const host = process.argv[3] ?? "audioworklet";
assert(host === "audioworklet" || host === "webaudio");
const session = process.env.ACACIA_AUDIO_BROWSER_SESSION ?? `acacia-audio-${process.pid}`;

function record(value: unknown): Record<string, unknown> {
  assert(value !== null && typeof value === "object" && !Array.isArray(value));
  return value as Record<string, unknown>;
}

async function command(args: string[]): Promise<unknown> {
  const child = Bun.spawn([
    "agent-browser", "--session", session, "--json",
    "--args", "--autoplay-policy=document-user-activation-required", ...args,
  ], { stdout: "pipe", stderr: "pipe" });
  const [output, error, code] = await Promise.all([
    new Response(child.stdout).text(), new Response(child.stderr).text(), child.exited,
  ]);
  assert.equal(code, 0, `${args.join(" ")}: ${error}\n${output}`);
  const result: unknown = JSON.parse(output);
  if (Array.isArray(result)) {
    for (const entry of result) assert.equal(record(entry).success, true, JSON.stringify(entry));
  } else {
    assert.equal(record(result).success, true, output);
  }
  return result;
}

async function batch(...commands: string[]): Promise<void> {
  await command(["batch", "--bail", ...commands]);
}

async function evaluate(expression: string): Promise<Record<string, unknown>> {
  const response = record(await command(["eval", expression]));
  return record(record(response.data).result);
}

function number(value: unknown): number {
  assert(typeof value === "number" && Number.isFinite(value));
  return value;
}

function contextState(state: Record<string, unknown>): string {
  assert(Array.isArray(state.contexts));
  assert(state.contexts.length > 0);
  for (const previous of state.contexts.slice(0, -1)) assert.equal(record(previous).state, 'closed');
  const context = record(state.contexts.at(-1));
  assert(typeof context.state === "string");
  return context.state;
}

try {
  await command([
    "batch", "--bail", `open ${url}`, "snapshot -i",
    "wait --fn Boolean(globalThis.audioAcceptance)",
  ]);
  const initial = await evaluate("globalThis.audioAcceptance.read()");
  assert.equal(initial.isolated, true);
  assert.equal(initial.resumed, false);
  assert.equal(initial.samples, 0);
  assert.equal(contextState(initial), "suspended");

  await batch("click #enable", "wait --fn globalThis.audioAcceptance.read().resumed", "wait 250");
  const playing = await evaluate("globalThis.audioAcceptance.read()");
  assert.equal(contextState(playing), "running");
  assert(number(playing.samples) > 0);
  assert(number(playing.peak) > 0.01);
  assert(number(playing.devicePeak) > 0.01);
  assert.equal(playing.worklets, host === "audioworklet" ? 1 : 0);
  assert.equal(playing.renderWorkers, host === "audioworklet" ? 1 : 0);
  const consoleLog = await command(["console"]);
  assert(JSON.stringify(consoleLog).includes(`audio output host ${host}`));

  await batch("click #suspend", "wait 350");
  const suspended = await evaluate("globalThis.audioAcceptance.read()");
  assert.equal(contextState(suspended), "suspended");
  assert.equal(suspended.resumed, false);
  await command(["wait", "350"]);
  const frozen = await evaluate("globalThis.audioAcceptance.read()");
  assert.equal(frozen.samples, suspended.samples);

  await batch("click #resume", "wait --fn globalThis.audioAcceptance.read().resumed", "click #stall");
  const stalled = await evaluate("globalThis.audioAcceptance.getStall()");
  const before = record(stalled.before);
  const after = record(stalled.after);
  const advance = number(after.samples) - number(before.samples);
  assert.equal(contextState(after), "running");
  if (host === "audioworklet") {
    assert(advance >= number(after.rate) * 0.4);
    assert(number(after.devicePeak) > 0.01, 'worklet output must survive a main-thread stall');
    assert.equal(after.outputUnderrunFrames, before.outputUnderrunFrames, 'main-thread stall must not starve the worklet');
  }
  else assert.equal(advance, 0);

  const beforeDelay = await evaluate("globalThis.audioAcceptance.read()");
  await batch("click #overrun", "wait 250");
  const afterDelay = await evaluate("globalThis.audioAcceptance.read()");
  assert.equal(number(afterDelay.producerDelays) - number(beforeDelay.producerDelays), 1);
  const missingFrames = number(afterDelay.outputUnderrunFrames) - number(beforeDelay.outputUnderrunFrames);
  if (host === "audioworklet") assert(missingFrames > 0);

  await batch("click #end", "wait 250");
  const ended = await evaluate("globalThis.audioAcceptance.read()");
  assert.equal(ended.alive, false);
  assert.equal(ended.producerDrops, 1, 'producer must release its DSP objects after shutdown');
  assert.equal(contextState(ended), "closed");
  assert.equal(ended.worklets, 0);
  assert.equal(ended.renderWorkers, 0);
  assert(number(ended.devicePeak) < 0.000001);
  await batch("click #restart", "click #enable", "wait 350");
  const restarted = await evaluate("globalThis.audioAcceptance.read()");
  assert.equal(restarted.alive, true);
  assert(Array.isArray(restarted.contexts));
  assert.equal(restarted.contexts.length, 2);
  assert.equal(contextState(restarted), "running");
  assert.equal(restarted.worklets, playing.worklets);
  assert.equal(restarted.renderWorkers, playing.renderWorkers);
  assert(number(restarted.devicePeak) > 0.01);
  await batch("click #measure", "wait --fn document.querySelector('#measurement').textContent.includes('complete')");
  const measurement = await evaluate("JSON.parse(document.querySelector('#measurement').textContent)");
  assert.equal(measurement.state, "complete");
  assert(Array.isArray(measurement.measurements));
  for (const entry of measurement.measurements) {
    const phase = record(entry);
    const start = record(phase.before);
    const finish = record(phase.after);
    assert.equal(start.visibility, finish.visibility, `${phase.name}: visibility changed`);
    if (host !== 'audioworklet') continue;
    assert.equal(finish.callbackDeadlineMisses, start.callbackDeadlineMisses, `${phase.name}: callback deadline`);
    assert.equal(finish.outputUnderrunFrames, start.outputUnderrunFrames, `${phase.name}: missing PCM`);
    assert.equal(record(finish.signal).silentFrames, record(start.signal).silentFrames, `${phase.name}: silent output`);
    assert.equal(record(finish.signal).discontinuities, record(start.signal).discontinuities, `${phase.name}: discontinuous output`);
  }
  await batch("click #end", "wait 250");
  const endedAgain = await evaluate("globalThis.audioAcceptance.read()");
  assert.equal(contextState(endedAgain), "closed");
  assert.equal(endedAgain.worklets, 0);
  assert.equal(endedAgain.renderWorkers, 0);
  assert(number(endedAgain.devicePeak) < 0.000001);
  const errors = record(record(await command(["errors"])).data).errors;
  assert.deepEqual(errors, []);
  console.log(JSON.stringify({ host, initial, playing, suspended, ended, restarted, measurement, stallSamples: advance, missingFrames }));
} finally {
  await command(["close"]);
}
