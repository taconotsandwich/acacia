import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { once } from "node:events";
import { appendFileSync, copyFileSync, existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";

type Platform = "ios" | "android";
interface Device {
  platform: Platform;
  device: string;
  bundle: string;
  launcher: string;
  runtime: string;
  sdk: string;
}
interface Measurement {
  case: string;
  metric: "nanoseconds";
  value: number;
}
export interface AndroidSdkPins {
  platform: string;
  buildTools: string;
  label: string;
}

export function readDevToolPin(root: string, key: string): string {
  const path = join(root, ".config/dev-tools.toml");
  const contents = readFileSync(path, "utf8");
  for (const rawLine of contents.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) continue;
    const eq = line.indexOf("=");
    if (eq < 0) continue;
    const name = line.slice(0, eq).trim();
    if (name !== key) continue;
    const rawValue = line.slice(eq + 1).trim();
    const match = /^"([^"]+)"(?:\s*#.*)?$/.exec(rawValue);
    if (match) return match[1];
    throw new Error(`${key} must be a nonempty string in ${path}`);
  }
  throw new Error(`missing ${key} in ${path}`);
}

export function resolveAndroidSdkPins(root: string, buildToolsOverride?: string): AndroidSdkPins {
  const platform = readDevToolPin(root, "android-platform");
  const trimmedOverride = buildToolsOverride?.trim();
  const buildTools = trimmedOverride ? trimmedOverride : readDevToolPin(root, "android-build-tools");
  return { platform, buildTools, label: `${platform}/build-tools-${buildTools}` };
}

const MARKER = "ACACIA_BENCH ";

function object(value: unknown): Record<string, unknown> {
  assert(value !== null && typeof value === "object" && !Array.isArray(value));
  return value as Record<string, unknown>;
}
function run(command: string, arguments_: string[], cwd?: string): string {
  const result = spawnSync(command, arguments_, {
    cwd,
    env: process.env,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  });
  if (result.stdout) process.stdout.write(result.stdout);
  if (result.stderr) process.stderr.write(result.stderr);
  if (result.error) throw result.error;
  assert.equal(result.status, 0, command + " failed: " + arguments_.join(" "));
  return result.stdout.trim();
}
function ownedDevice(platform: Platform): string {
  const device = process.env[platform === "ios" ? "ACACIA_BENCH_IOS_SIMULATOR" : "ACACIA_BENCH_ANDROID_SERIAL"];
  assert(device, "select an explicitly owned simulator or emulator");
  if (platform === "android") assert(/^emulator-[0-9]+$/.test(device), "only an owned Android emulator may be used");
  return device;
}
function simulatorRuntime(device: string): string {
  const listing = object(JSON.parse(run("xcrun", ["simctl", "list", "devices", "available", "--json"])) as unknown);
  for (const [runtime, devices] of Object.entries(object(listing.devices))) {
    assert(Array.isArray(devices));
    for (const entry of devices) {
      const item = object(entry);
      if (item.udid === device) {
        assert.equal(item.state, "Booted", "the explicitly owned simulator must already be booted");
        assert.equal(item.isAvailable, true);
        return runtime;
      }
    }
  }
  throw new Error("the explicitly owned iOS simulator is unavailable");
}
function prepare(root: string, destination: string, platform: Platform): void {
  assert(process.env.ACACIA_BENCH_RUN === undefined, "mobile preparation is forbidden during benchmark execution");
  mkdirSync(destination, { recursive: true });
  const device = ownedDevice(platform);
  const bundle = "com.acacia.audio.bench.b" + randomBytes(8).toString("hex");
  let launcher: string;
  let runtime: string;
  let sdk: string;
  let artifact: string;
  if (platform === "ios") {
    assert.equal(process.platform, "darwin", "iOS preparation requires macOS and Xcode");
    launcher = "xcrun";
    runtime = simulatorRuntime(device);
    sdk = run(launcher, ["--sdk", "iphonesimulator", "--show-sdk-version"]);
    run("node", [
      join(root, "crates/acacia-audio/tests/fixtures/ios-audio/build.ts"),
      "--out", destination, "--bundle-id", bundle,
    ]);
    artifact = join(destination, "AudioChecks.app");
    assert(existsSync(join(artifact, "AudioChecks")), "iOS app was not built");
    run(launcher, ["simctl", "install", device, artifact]);
    run(launcher, ["simctl", "privacy", device, "grant", "microphone", bundle]);
  } else {
    assert(process.env.ANDROID_HOME, "ANDROID_HOME is required");
    launcher = join(process.env.ANDROID_HOME, "platform-tools", process.platform === "win32" ? "adb.exe" : "adb");
    const devices = run(launcher, ["devices"]);
    assert(devices.split(/\r?\n/).some(line => line.split(/\s+/)[0] === device && line.split(/\s+/)[1] === "device"),
      "the explicitly owned Android emulator is not running");
    runtime = run(launcher, ["-s", device, "shell", "getprop", "ro.build.fingerprint"]);
    sdk = resolveAndroidSdkPins(root, process.env.ANDROID_BUILD_TOOLS).label;
    run("node", [
      join(root, "crates/acacia-audio/tests/fixtures/android-input/build.ts"),
      "--out", destination, "--bundle-id", bundle,
    ]);
    artifact = join(destination, "audio-input-checks.apk");
    assert(existsSync(artifact), "Android app was not built");
    run(launcher, ["-s", device, "install", "-r", "--no-streaming", artifact]);
    run(launcher, ["-s", device, "shell", "pm", "grant", bundle, "android.permission.RECORD_AUDIO"]);
  }
  const metadata: Device = { platform, device, bundle, launcher, runtime, sdk };
  writeFileSync(join(destination, "device.json"), JSON.stringify(metadata));
  copyFileSync(join(root, "crates/acacia-audio/tests/fixtures/mobile-benchmark.ts"), join(destination, "mobile-benchmark.ts"));
}
function load(destination: string, platform: Platform): Device {
  const value = object(JSON.parse(readFileSync(join(destination, "device.json"), "utf8")) as unknown);
  assert.equal(value.platform, platform, "prepared mobile platform changed");
  assert(value.platform === "ios" || value.platform === "android");
  const string = (key: string): string => {
    const item = value[key];
    assert(typeof item === "string" && item.length > 0, "invalid prepared mobile field: " + key);
    return item;
  };
  const bundle = string("bundle");
  assert(/^com\.acacia\.audio\.bench\.b[0-9a-f]+$/.test(bundle), "only a prepared dedicated app may be launched");
  return {
    platform: value.platform,
    device: string("device"),
    bundle,
    launcher: string("launcher"),
    runtime: string("runtime"),
    sdk: string("sdk"),
  };
}
function measurement(line: string, expected: string): Measurement | undefined {
  const at = line.indexOf(MARKER);
  if (at < 0) return;
  const value = object(JSON.parse(line.slice(at + MARKER.length)) as unknown);
  assert.equal(value.case, expected, "unregistered mobile measurement");
  assert.equal(value.metric, "nanoseconds");
  assert(typeof value.value === "number" && Number.isFinite(value.value) && value.value >= 0);
  return { case: expected, metric: "nanoseconds", value: value.value };
}
function stop(device: Device): void {
  if (device.platform === "android") {
    run(device.launcher, ["-s", device.device, "shell", "am", "force-stop", device.bundle]);
  } else {
    // The fixture normally exits after its final PASS; terminate is idempotent here.
    spawnSync(device.launcher, ["simctl", "terminate", device.device, device.bundle], { stdio: "ignore" });
  }
}
async function execute(destination: string, platform: Platform): Promise<void> {
  const device = load(destination, platform);
  assert.equal(device.device, ownedDevice(device.platform), "owned device selection changed; prepare again");
  if (device.platform === "ios") {
    assert.equal(simulatorRuntime(device.device), device.runtime, "prepared simulator runtime changed");
  } else {
    assert.equal(
      run(device.launcher, ["-s", device.device, "shell", "getprop", "ro.build.fingerprint"]),
      device.runtime,
      "prepared emulator runtime changed",
    );
  }
  const output = process.env.ACACIA_BENCH_OUTPUT;
  assert(output, "ACACIA_BENCH_OUTPUT is required");
  const expected = device.platform === "ios" ? "audio.ios.notification-wake" : "audio.android.input-close";
  const token = randomBytes(12).toString("hex");
  for (const [key, value] of Object.entries({
    device: device.platform + ":" + device.device,
    runtime: device.runtime,
    sdk: device.sdk,
  })) appendFileSync(output, JSON.stringify({ context: "mobile." + key, value }) + "\n");

  let logs: ChildProcess;
  if (device.platform === "ios") {
    logs = spawn(device.launcher, [
      "simctl", "launch", "--console-pty", "--terminate-running-process",
      device.device, device.bundle, "--acacia-bench",
    ], { stdio: ["ignore", "pipe", "inherit"] });
  } else {
    stop(device);
    logs = spawn(device.launcher, [
      "-s", device.device, "logcat", "-T", "1", "-v", "brief", "AcaciaInputChecks:I", "*:S",
    ], { stdio: ["ignore", "pipe", "inherit"] });
  }
  const closed = once(logs, "close");
  assert(logs.stdout, "mobile app console was not captured");
  const stream = logs.stdout;
  let passed = false;
  let observed: Measurement | undefined;
  const read = (async (): Promise<void> => {
    for await (const line of createInterface({ input: stream })) {
      console.log(line);
      if (device.platform === "android" && !line.includes("ACACIA_BENCH_RUN " + token + " ")) continue;
      if (line.includes("FAIL ")) throw new Error(line);
      const value = measurement(line, expected);
      if (value) {
        assert(observed === undefined, "duplicate mobile measurement");
        observed = value;
      }
      if (line.includes("PASS ")) passed = true;
      if (passed && observed) return;
    }
    throw new Error("mobile console ended before a complete benchmark report");
  })();
  let timeout: ReturnType<typeof setTimeout> | undefined;
  try {
    if (device.platform === "android") run(device.launcher, [
      "-s", device.device, "shell", "am", "start", "-W", "-n",
      device.bundle + "/com.acacia.audio.input.ProbeActivity", "--ez", "benchmark_checks", "true",
      "--es", "acacia_bench_run", token,
    ]);
    await Promise.race([
      read,
      new Promise<never>((_, reject) => {
        timeout = setTimeout(() => reject(new Error("mobile benchmark timed out")), 120_000);
      }),
    ]);
    assert(passed && observed, "mobile workload did not complete");
    appendFileSync(output, JSON.stringify(observed) + "\n");
  } finally {
    clearTimeout(timeout);
    try { stop(device); }
    finally {
      logs.kill();
      await closed;
      await read.catch(() => {});
    }
  }
}
async function main(): Promise<void> {
  const args = process.argv.slice(2);
  const mode = args.at(-1);
  assert(mode === "ios" || mode === "android", "unknown mobile benchmark platform");
  const platform: Platform = mode;
  if (args[0] === "prepare" && args.length === 4) {
    prepare(resolve(args[1]), resolve(args[2]), platform);
  } else if (args[0] === "run" && args.length === 3) {
    await execute(resolve(args[1]), platform);
  } else {
    throw new Error("expected prepare ROOT DEST ios|android or run DEST ios|android");
  }
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(import.meta.filename)) {
  await main();
}
