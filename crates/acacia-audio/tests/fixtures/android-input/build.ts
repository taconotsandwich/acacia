import { existsSync, mkdirSync, copyFileSync } from "node:fs";
import { join, resolve } from "node:path";

const sdk = process.env.ANDROID_HOME;
const ndk = process.env.ANDROID_NDK_HOME;
const java = process.env.JAVA_HOME;
if (!sdk || !ndk || !java) throw new Error("Set ANDROID_HOME, ANDROID_NDK_HOME, and JAVA_HOME.");
const root = import.meta.dir;
const target = resolve(root, "target");
const build = join(target, "apk");
const classes = join(build, "classes");
const payload = join(build, "payload");
const libraries = join(payload, "lib", "arm64-v8a");
for (const directory of [classes, libraries]) mkdirSync(directory, { recursive: true });
const host = process.platform === "darwin" ? "darwin-x86_64" : "linux-x86_64";
const clang = join(ndk, "toolchains", "llvm", "prebuilt", host, "bin", "aarch64-linux-android26-clang");
const buildTools = join(sdk, "build-tools", process.env.ANDROID_BUILD_TOOLS ?? "36.1.0");
const androidJar = join(sdk, "platforms", "android-35", "android.jar");
const environment = {
  ...process.env,
  CARGO_TARGET_DIR: target,
  CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER: clang,
  RUSTFLAGS: "-C link-arg=-Wl,-z,max-page-size=16384",
};

async function run(command: string[], cwd = root): Promise<void> {
  const child = Bun.spawn(command, { cwd, env: environment, stdout: "inherit", stderr: "inherit" });
  if (await child.exited !== 0) throw new Error(`Failed: ${command[0]}`);
}

if (!process.argv.includes("--package-only")) {
  await run(["cargo", "build", "--locked", "--offline", "--target", "aarch64-linux-android"]);
}
copyFileSync(join(target, "aarch64-linux-android", "debug", "libacacia_audio_android_input.so"), join(libraries, "libacacia_audio_android_input.so"));
const audioJava = [...new Bun.Glob("*.java").scanSync({ cwd: resolve(root, "../../../platform/android/com/acacia/audio"), absolute: true })];
await run([join(java, "bin", "javac"), "--release", "8", "-classpath", androidJar, "-d", classes, "ProbeActivity.java", "DeviceConnection.java", "MidiProbeDevice.java", ...audioJava]);
const compiled = [...new Bun.Glob("**/*.class").scanSync({ cwd: classes, absolute: true })];
await run([join(buildTools, "d8"), "--min-api", "26", "--lib", androidJar, "--output", payload, ...compiled]);
const unsigned = join(build, "unsigned.apk");
const resources = join(build, "resources.zip");
await run([join(buildTools, "aapt2"), "compile", "--dir", "res", "-o", resources]);
await run([join(buildTools, "aapt2"), "link", "-I", androidJar, "--manifest", "AndroidManifest.xml", "-o", unsigned, resources]);
await run([join(java, "bin", "jar"), "uf", unsigned, "-C", payload, "."]);
const apk = join(target, "audio-input-checks.apk");
await run([join(buildTools, "zipalign"), "-f", "-P", "16", "4", unsigned, apk]);
const key = join(build, "debug.keystore");
if (!existsSync(key)) {
  await run([join(java, "bin", "keytool"), "-genkeypair", "-keystore", key, "-storepass", "android", "-keypass", "android", "-alias", "androiddebugkey", "-keyalg", "RSA", "-validity", "365", "-dname", "CN=Acacia Audio Test", "-noprompt"]);
}
await run([join(buildTools, "apksigner"), "sign", "--ks", key, "--ks-pass", "pass:android", "--key-pass", "pass:android", apk]);
console.log(apk);
