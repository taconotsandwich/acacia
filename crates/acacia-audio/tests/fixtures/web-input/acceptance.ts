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
      assert(Date.now() < deadline, `timed out waiting for ${expression}`);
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
  assert.equal(initial.capturing, false);
  assert.equal(initial.framesRead, 0);
  assert.equal(initial.format, null);

  await granted.run(["click", "#start"]);
  await granted.waitFor(reading);
  await granted.run(["wait", "1000"]);
  const capturing = await granted.read();
  assertTone(capturing, rate, 1);

  await granted.run(["click", "#stop"]);
  const stopped = await granted.read();
  assert.equal(stopped.capturing, false);
  assert.equal(stopped.format, null);
  assert.equal(stopped.error, null);

  await granted.run(["click", "#start"]);
  await granted.waitFor(reading);
  const restarted = await granted.read();
  assert.equal(restarted.capturing, true);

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

  await denied.run(["open", url]);
  await denied.waitFor(ready);
  await denied.run(["click", "#start"]);
  await denied.waitFor("globalThis.audioAcceptance.read().lostNotices > 0");
  const refused = await denied.read();
  assert.equal(refused.startError, null);
  assert.equal(refused.capturing, false);
  assert.equal(refused.lostNotices, 1);
  assert.equal(refused.framesRead, 0);
  // Headless Chromium refuses the prompt as NotSupportedError, a browser
  // with permission UI as NotAllowedError; the game sees the reason either way.
  assert(/getUserMedia: (NotAllowedError|NotSupportedError)/.test(String(refused.error)), `error ${refused.error}`);
  assert.deepEqual(await denied.pageErrors(), []);

  console.log(JSON.stringify({ initial, capturing, stopped, restarted, stereo, ended, refused }));
} finally {
  await granted.close();
  await denied.close();
  rmSync(scratch, { recursive: true, force: true });
}
