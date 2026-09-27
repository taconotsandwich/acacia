// Drives the served fixture through agent-browser (0.10 or later) with
// Chromium's fake microphone playing a known tone, then once more with the
// permission refused. Build and serve first:
//   cargo build --target wasm32-unknown-unknown
//   wasm-bindgen --target web --out-dir target/pkg target/wasm32-unknown-unknown/debug/acacia_audio_web_input.wasm
//   bun serve.ts 4180
//   bun acceptance.ts http://127.0.0.1:4180
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const url = process.argv[2] ?? "http://127.0.0.1:4180";
const rate = 48_000;
const amplitude = 0.5;
const sessionBase = process.env.ACACIA_AUDIO_BROWSER_SESSION ?? `acacia-audio-input-${process.pid}`;
const scratch = mkdtempSync(join(tmpdir(), "acacia-audio-input-"));
const tone = join(scratch, "tone.wav");
writeFileSync(tone, sineWav(440, amplitude, rate, 2));

function sineWav(hz: number, peak: number, sampleRate: number, seconds: number): Uint8Array {
  const frames = sampleRate * seconds;
  const data = new DataView(new ArrayBuffer(44 + frames * 2));
  const ascii = (offset: number, text: string) => {
    for (let index = 0; index < text.length; index++) data.setUint8(offset + index, text.charCodeAt(index));
  };
  ascii(0, "RIFF"); data.setUint32(4, 36 + frames * 2, true); ascii(8, "WAVE");
  ascii(12, "fmt "); data.setUint32(16, 16, true); data.setUint16(20, 1, true); data.setUint16(22, 1, true);
  data.setUint32(24, sampleRate, true); data.setUint32(28, sampleRate * 2, true);
  data.setUint16(32, 2, true); data.setUint16(34, 16, true);
  ascii(36, "data"); data.setUint32(40, frames * 2, true);
  for (let frame = 0; frame < frames; frame++) {
    const value = Math.sin((2 * Math.PI * hz * frame) / sampleRate) * peak;
    data.setInt16(44 + frame * 2, Math.round(value * 32767), true);
  }
  return new Uint8Array(data.buffer);
}

function record(value: unknown): Record<string, unknown> {
  assert(value !== null && typeof value === "object" && !Array.isArray(value));
  return value as Record<string, unknown>;
}

function number(value: unknown): number {
  assert(typeof value === "number" && Number.isFinite(value));
  return value;
}

class Browser {
  constructor(private readonly session: string, private readonly args: string[]) {}

  async command(args: string[]): Promise<unknown> {
    const child = Bun.spawn([
      "agent-browser", "--session", this.session, "--json", "--args", this.args.join(","), ...args,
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

  async run(...commands: string[][]): Promise<void> {
    for (const command of commands) await this.command(command);
  }

  async evaluate(expression: string): Promise<unknown> {
    const response = record(await this.command(["eval", expression]));
    return record(response.data).result;
  }

  async read(): Promise<Record<string, unknown>> {
    return record(await this.evaluate("globalThis.audioAcceptance.read()"));
  }

  /// Poll `expression` until it is true.
  async waitFor(expression: string, timeoutMs = 20_000): Promise<void> {
    const deadline = Date.now() + timeoutMs;
    while (!(await this.evaluate(expression))) {
      if (Date.now() >= deadline) {
        assert.fail(`timed out waiting for ${expression}: ${JSON.stringify(await this.read())}`);
      }
      await Bun.sleep(150);
    }
  }

  async pageErrors(): Promise<unknown> {
    return record(record(await this.command(["errors"])).data).errors;
  }

  async close(): Promise<void> {
    await this.command(["close"]).catch(() => undefined);
  }
}

function assertTone(state: Record<string, unknown>, sampleRate: number, channels: number): void {
  assert.equal(state.startError, null);
  assert.deepEqual(state.processing, { echo: 1, noise: 1, gain: 1 });
  assert.equal(state.capturing, true);
  const format = record(state.format);
  assert.equal(format.sampleRate, sampleRate);
  assert.equal(format.deviceSampleRate, sampleRate);
  assert.equal(format.channels, channels);
  assert.equal(format.deviceChannels, channels);
  assert(typeof format.deviceName === "string" && format.deviceName.length > 0, "track label");
  assert(typeof format.deviceId === "string" && format.deviceId.length > 0, "track device id");
  assert(number(state.framesRead) >= sampleRate * 0.5, `frames read ${state.framesRead}`);
  assert(number(state.captured) >= number(state.framesRead));
  const peak = number(state.peak);
  assert(Math.abs(peak - amplitude) < 0.1, `peak ${peak}`);
  const rms = number(state.rms);
  assert(Math.abs(rms - amplitude / Math.SQRT2) < 0.05, `rms ${rms}`);
  assert.equal(state.overflowFrames, 0);
  assert.equal(state.error, null);
  assert.equal(state.readError, null);
  assert.equal(state.lostNotices, 0);
}

const granted = new Browser(`${sessionBase}-granted`, [
  "--use-fake-device-for-media-stream",
  "--use-fake-ui-for-media-stream",
  `--use-file-for-fake-audio-capture=${tone}`,
]);
const denied = new Browser(`${sessionBase}-denied`, [
  "--use-fake-device-for-media-stream",
  "--deny-permission-prompts",
]);
const ready = "Boolean(globalThis.audioAcceptance)";
const reading = "globalThis.audioAcceptance.read().framesRead > 0";

try {
  await granted.run(["open", url]);
  await granted.waitFor(ready);
  const initial = await granted.read();
  assert.equal(initial.alive, true);
  assert([0, 2].includes(number(initial.sessionState)));
  assert.equal(initial.capturing, false);
  assert.equal(initial.framesRead, 0);
  assert.equal(initial.format, null);

  await granted.evaluate(`(() => {
    globalThis.captureContexts = [];
    const source = AudioContext.prototype.createMediaStreamSource;
    AudioContext.prototype.createMediaStreamSource = function(stream) {
      globalThis.captureContexts.push(this);
      globalThis.captureTrack = stream.getAudioTracks()[0];
      return source.call(this, stream);
    };
  })()`);
  await granted.run(["click", "#start"]);
  await granted.waitFor(reading);
  await granted.run(["wait", "1000"]);
  const capturing = await granted.read();
  assertTone(capturing, rate, 1);

  await granted.waitFor("globalThis.audioAcceptance.read().sessionState === 0");
  await granted.evaluate("globalThis.audioAcceptance.suspendOutput()");
  await granted.waitFor("globalThis.audioAcceptance.read().sessionState === 2");
  const outputSuspended = await granted.read();
  await granted.run(["wait", "200"]);
  assert.equal((await granted.read()).clockSamples, outputSuspended.clockSamples);
  await granted.evaluate("globalThis.audioAcceptance.pauseMixer(true)");
  await granted.evaluate("globalThis.audioAcceptance.resumeOutput()");
  await granted.waitFor("globalThis.audioAcceptance.read().sessionState === 0");
  const outputResumed = await granted.read();
  assert.equal(outputResumed.paused, true);
  assert.equal(outputResumed.clockSamples, outputSuspended.clockSamples);
  await granted.evaluate("globalThis.audioAcceptance.pauseMixer(false)");
  await granted.waitFor(`globalThis.audioAcceptance.read().clockSamples > ${number(outputSuspended.clockSamples)}`);

  await granted.evaluate(`(async () => {
    const media = navigator.mediaDevices;
    const enumerate = media.enumerateDevices.bind(media);
    globalThis.restoreEnumeration = () => { media.enumerateDevices = enumerate; };
    globalThis.oldDevices = await enumerate();
    globalThis.newDevices = await enumerate();
    Object.defineProperty(globalThis.oldDevices[0], 'label', { value: 'Removed microphone' });
    Object.defineProperty(globalThis.newDevices[0], 'label', { value: 'Current microphone' });
    globalThis.enumerations = [];
    media.enumerateDevices = () => new Promise(resolve => globalThis.enumerations.push(resolve));
    globalThis.audioAcceptance.watchDevices(true);
    media.dispatchEvent(new Event('devicechange'));
  })()`);
  assert.equal(await granted.evaluate("globalThis.enumerations.length"), 2);
  await granted.evaluate("globalThis.enumerations[1](globalThis.newDevices)");
  await granted.waitFor("globalThis.audioAcceptance.read().deviceNames.includes('Current microphone')");
  const freshDevices = await granted.read();
  await granted.evaluate("globalThis.enumerations[0](globalThis.oldDevices)");
  assert.deepEqual((await granted.read()).deviceNames, freshDevices.deviceNames);
  assert.equal((await granted.read()).deviceGeneration, freshDevices.deviceGeneration);
  await granted.evaluate(`(() => {
    navigator.mediaDevices.dispatchEvent(new Event('devicechange'));
    globalThis.audioAcceptance.watchDevices(false);
    globalThis.enumerations[2](globalThis.oldDevices);
    navigator.mediaDevices.dispatchEvent(new Event('devicechange'));
  })()`);
  assert.equal(await granted.evaluate("globalThis.enumerations.length"), 3);
  assert.deepEqual((await granted.read()).deviceNames, freshDevices.deviceNames);
  await granted.evaluate("globalThis.audioAcceptance.refreshDevices()");
  assert.equal(await granted.evaluate("globalThis.enumerations.length"), 4);
  await granted.evaluate("globalThis.enumerations[3](globalThis.oldDevices)");
  await granted.waitFor("globalThis.audioAcceptance.read().deviceNames.includes('Removed microphone')");
  await granted.evaluate("globalThis.restoreEnumeration()");

  const gaps = number(capturing.discontinuities);
  await granted.evaluate("globalThis.captureContexts.at(-1).suspend()");
  await granted.run(["wait", "200"]);
  const suspended = await granted.read();
  await granted.run(["wait", "200"]);
  assert.equal((await granted.read()).captured, suspended.captured);
  assert.equal(suspended.capturing, true);
  await granted.evaluate("globalThis.captureContexts.at(-1).resume()");
  await granted.waitFor(`globalThis.audioAcceptance.read().captured > ${number(suspended.captured)}`);
  const resumed = await granted.read();
  assert(number(resumed.discontinuities) > gaps);
  assert.equal(resumed.lostNotices, 0);

  await granted.evaluate(`(() => {
    Object.defineProperty(globalThis.captureTrack, 'muted', { configurable: true, value: true });
    globalThis.captureTrack.dispatchEvent(new Event('mute'));
  })()`);
  await granted.run(["wait", "200"]);
  const muted = await granted.read();
  await granted.run(["wait", "200"]);
  assert.equal((await granted.read()).captured, muted.captured);
  await granted.evaluate(`(() => {
    delete globalThis.captureTrack.muted;
    globalThis.captureTrack.dispatchEvent(new Event('unmute'));
  })()`);
  await granted.waitFor(`globalThis.audioAcceptance.read().captured > ${number(muted.captured)}`);
  const unmuted = await granted.read();
  assert(number(unmuted.discontinuities) > number(resumed.discontinuities));

  await granted.evaluate(`(() => {
    globalThis.captureTrack.dispatchEvent(new Event('mute'));
    globalThis.captureTrack.dispatchEvent(new Event('unmute'));
  })()`);
  await granted.waitFor(`globalThis.audioAcceptance.read().discontinuities > ${number(unmuted.discontinuities)}`);
  assert.equal((await granted.read()).lostNotices, 0);

  await granted.run(["click", "#stop"]);
  const stopped = await granted.read();
  assert.equal(stopped.capturing, false);
  assert.equal(stopped.format, null);
  assert.equal(stopped.error, null);

  await granted.run(["click", "#start"]);
  await granted.waitFor(reading);
  const restarted = await granted.read();
  assert.equal(restarted.capturing, true);

  await granted.evaluate("globalThis.captureContexts.at(-1).close()");
  await granted.waitFor("globalThis.audioAcceptance.read().lostNotices > 0");
  const closed = await granted.read();
  assert.equal(closed.capturing, false);
  assert.match(String(closed.error), /AudioContext closed/);

  await granted.run(["open", `${url}/?rate=44100&channels=2&buffer=128&latency=200`]);
  await granted.waitFor(ready);
  await granted.run(["click", "#start"]);
  await granted.waitFor(reading);
  await granted.run(["wait", "1000"]);
  const stereo = await granted.read();
  assertTone(stereo, 44_100, 2);

  await granted.run(["click", "#end"]);
  const ended = await granted.read();
  assert.equal(ended.alive, false);
  assert.deepEqual(await granted.pageErrors(), []);

  await granted.run(["open", `${url}/?echo=2&noise=2&gain=2`]);
  await granted.waitFor(ready);
  await granted.run(["click", "#start"]);
  await granted.waitFor(reading);
  const processed = await granted.read();
  assert.deepEqual(processed.processing, { echo: 2, noise: 2, gain: 2 });

  await granted.run(["open", `${url}/?echo=3&noise=3&gain=3`]);
  await granted.waitFor(ready);
  await granted.run(["click", "#start"]);
  await granted.waitFor(reading);
  await granted.run(["wait", "1000"]);
  const requiredRaw = await granted.read();
  assertTone(requiredRaw, rate, 1);

  await granted.run(["open", `${url}/?echo=2`]);
  await granted.waitFor(ready);
  await granted.evaluate(`(() => {
    const original = navigator.mediaDevices.getSupportedConstraints.bind(navigator.mediaDevices);
    navigator.mediaDevices.getSupportedConstraints = () => ({ ...original(), echoCancellation: false });
  })()`);
  await granted.run(["click", "#start"]);
  await granted.waitFor("globalThis.audioAcceptance.read().startError !== null");
  const unsupported = await granted.read();
  assert.equal(unsupported.capturing, false);
  assert.match(String(unsupported.startError), /echo_cancellation/);

  await granted.run(["open", `${url}/?echo=2`]);
  await granted.waitFor(ready);
  await granted.evaluate(`(() => {
    const original = MediaStreamTrack.prototype.getSettings;
    MediaStreamTrack.prototype.getSettings = function() { return { ...original.call(this), echoCancellation: false }; };
    const open = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
    navigator.mediaDevices.getUserMedia = async constraints => {
      const stream = await open(constraints);
      globalThis.rejectedCapture = stream;
      return stream;
    };
  })()`);
  await granted.run(["click", "#start"]);
  await granted.waitFor("globalThis.audioAcceptance.read().lostNotices > 0");
  const unconfirmed = await granted.read();
  assert.equal(unconfirmed.capturing, false);
  assert.match(String(unconfirmed.error), /echo_cancellation/);
  assert.equal(await granted.evaluate("globalThis.rejectedCapture.getTracks().every(track => track.readyState === 'ended')"), true);

  await granted.run(["open", url]);
  await granted.waitFor(ready);
  await granted.evaluate(`navigator.mediaDevices.getUserMedia = async () => {
    throw new DOMException('permission refused', 'NotAllowedError');
  }`);
  await granted.run(["click", "#start"]);
  await granted.waitFor("globalThis.audioAcceptance.read().startError !== null");
  const refused = await granted.read();
  assert.equal(refused.permission, 3);
  assert.equal(refused.permissionError, null);
  assert.equal(refused.capturing, false);
  assert.equal(refused.framesRead, 0);

  await granted.run(["open", url]);
  await granted.waitFor(ready);
  await granted.evaluate(`(() => {
    const original = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
    navigator.mediaDevices.getUserMedia = async () => {
      navigator.mediaDevices.getUserMedia = original;
      throw new DOMException('device unavailable', 'NotReadableError');
    };
  })()`);
  await granted.run(["click", "#start"]);
  await granted.waitFor("globalThis.audioAcceptance.read().startError !== null");
  const unavailable = await granted.read();
  assert.equal(unavailable.permission, 0);
  assert.match(String(unavailable.permissionError), /device unavailable/);
  assert.equal(unavailable.capturing, false);
  await granted.run(["click", "#start"]);
  await granted.waitFor(reading);
  assert.equal((await granted.read()).permissionError, null);

  await denied.run(["open", url]);
  await denied.waitFor(ready);
  await denied.run(["click", "#start"]);
  await denied.waitFor("globalThis.audioAcceptance.read().startError !== null");
  const blocked = await denied.read();
  assert.match(String(blocked.startError), /permission|NotAllowedError|NotSupportedError|Not supported/i);
  assert([0, 3].includes(number(blocked.permission)));
  assert.equal(blocked.capturing, false);
  assert.equal(blocked.lostNotices, 0);
  assert.equal(blocked.framesRead, 0);

  assert.deepEqual(await denied.pageErrors(), []);

  console.log(JSON.stringify({ initial, capturing, outputSuspended, outputResumed, suspended, resumed, muted, unmuted, closed, stopped, restarted, stereo, ended, processed, requiredRaw, unsupported, unconfirmed, refused, unavailable, blocked }));
} finally {
  await granted.close();
  await denied.close();
  rmSync(scratch, { recursive: true, force: true });
}
