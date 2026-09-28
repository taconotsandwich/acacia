import { join } from "node:path";

const sdk = process.env.ANDROID_HOME;
const serial = process.argv[2];
if (!sdk || !serial?.startsWith("emulator-")) {
  throw new Error("Set ANDROID_HOME and pass the owned emulator serial.");
}
const adb = join(sdk, "platform-tools", "adb");
const application = "com.acacia.audio.input";
const remoteFixture = "/data/local/tmp/acacia-audio-notifications.apk";
async function run(args: string[]): Promise<void> {
  const child = Bun.spawn([adb, "-s", serial, ...args], { stdout: "inherit", stderr: "inherit" });
  if (await child.exited !== 0) throw new Error(`adb failed: ${args.join(" ")}`);
}
async function connection(connected: boolean): Promise<void> {
  await run(["shell", `CLASSPATH=${remoteFixture}`, "app_process", "/system/bin",
    `${application}.DeviceConnection`, connected ? "1" : "0"]);
}

await run(["install", "-r", join(import.meta.dir, "target", "audio-input-checks.apk")]);
await run(["push", join(import.meta.dir, "target", "audio-input-checks.apk"), remoteFixture]);
await run(["shell", "am", "force-stop", application]);
await connection(false);
const logs = Bun.spawn([adb, "-s", serial, "logcat", "-T", "1", "-v", "brief",
  "AcaciaDeviceChecks:I", "AcaciaInputChecks:I", "*:S"], { stdout: "pipe", stderr: "inherit" });
let added = false;
let removed = false;
let ready = false;
const decoder = new TextDecoder();
const read = (async (): Promise<void> => {
  let pending = "";
  for await (const chunk of logs.stdout) {
    pending += decoder.decode(chunk, { stream: true });
    let newline: number;
    while ((newline = pending.indexOf("\n")) !== -1) {
      const line = pending.slice(0, newline);
      pending = pending.slice(newline + 1);
      console.log(line);
      if (line.includes("READY ") && !ready) {
        ready = true;
        await connection(true);
      } else if (ready && line.includes("ADDED ") && !added) {
        added = true;
        await connection(false);
      } else if (ready && line.includes("REMOVED")) {
        removed = true;
      } else if (ready && line.includes("PASS ")) {
        if (!added || !removed) throw new Error("Incomplete device change sequence");
        return;
      } else if (line.includes("FAIL ")) {
        throw new Error(line);
      }
    }
  }
  throw new Error("Device acceptance log ended before completion");
})();
let timeout: ReturnType<typeof setTimeout> | undefined;
try {
  await run(["shell", "am", "start", "-n", `${application}/.ProbeActivity`, "--ez", "device_checks", "true"]);
  await Promise.race([
    read,
    new Promise<never>((_, reject) => { timeout = setTimeout(() => reject(new Error("Device acceptance timed out")), 55_000); }),
  ]);
} finally {
  clearTimeout(timeout);
  const cleanup = await Promise.allSettled([
    connection(false),
    run(["shell", "am", "force-stop", application]),
  ]);
  logs.kill();
  await logs.exited;
  await read.catch(() => {});
  await run(["shell", "rm", remoteFixture]);
  for (const result of cleanup) {
    if (result.status === "rejected") throw result.reason;
  }
}
