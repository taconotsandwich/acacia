import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { join } from "node:path";
import { createInterface } from "node:readline";

const sdk = process.env.ANDROID_HOME;
const serial = process.argv[2];
if (!sdk || !serial?.startsWith("emulator-")) {
  throw new Error("Set ANDROID_HOME and pass the owned emulator serial.");
}
const adb = join(sdk, "platform-tools", "adb");
const application = "com.acacia.audio.input";
const remoteFixture = "/data/local/tmp/acacia-audio-notifications.apk";
function run(args: string[]): void {
  const result = spawnSync(adb, ["-s", serial, ...args], { stdio: "inherit" });
  if (result.status !== 0) throw new Error(`adb failed: ${args.join(" ")}`);
}
function connection(connected: boolean): void {
  run(["shell", `CLASSPATH=${remoteFixture}`, "app_process", "/system/bin",
    `${application}.DeviceConnection`, connected ? "1" : "0"]);
}

run(["install", "-r", join(import.meta.dirname, "target", "audio-input-checks.apk")]);
run(["push", join(import.meta.dirname, "target", "audio-input-checks.apk"), remoteFixture]);
run(["shell", "am", "force-stop", application]);
connection(false);
const logs = spawn(adb, ["-s", serial, "logcat", "-T", "1", "-v", "brief",
  "AcaciaDeviceChecks:I", "AcaciaInputChecks:I", "*:S"], { stdio: ["ignore", "pipe", "inherit"] });
const closed = once(logs, "close");
let added = false;
let removed = false;
let ready = false;
const read = (async (): Promise<void> => {
  for await (const line of createInterface({ input: logs.stdout })) {
    console.log(line);
    if (line.includes("READY ") && !ready) {
      ready = true;
      connection(true);
    } else if (ready && line.includes("ADDED ") && !added) {
      added = true;
      connection(false);
    } else if (ready && line.includes("REMOVED")) {
      removed = true;
    } else if (ready && line.includes("PASS ")) {
      if (!added || !removed) throw new Error("Incomplete device change sequence");
      return;
    } else if (line.includes("FAIL ")) {
      throw new Error(line);
    }
  }
  throw new Error("Device acceptance log ended before completion");
})();
let timeout: ReturnType<typeof setTimeout> | undefined;
try {
  run(["shell", "am", "start", "-n", `${application}/.ProbeActivity`, "--ez", "device_checks", "true"]);
  await Promise.race([
    read,
    new Promise<never>((_, reject) => { timeout = setTimeout(() => reject(new Error("Device acceptance timed out")), 55_000); }),
  ]);
} finally {
  clearTimeout(timeout);
  const cleanup = [
    () => connection(false),
    () => run(["shell", "am", "force-stop", application]),
  ].map(step => {
    try {
      step();
      return undefined;
    } catch (error) {
      return error;
    }
  });
  logs.kill();
  await closed;
  await read.catch(() => {});
  run(["shell", "rm", remoteFixture]);
  for (const error of cleanup) {
    if (error !== undefined) throw error;
  }
}
