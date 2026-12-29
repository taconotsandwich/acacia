import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, copyFileSync, readdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

import { resolveAndroidSdkPins } from "../mobile-benchmark.ts";

export interface AndroidInputBuildPaths {
  buildTools: string;
  androidJar: string;
}

export function resolveAndroidInputBuildPaths(
  sdk: string,
  repoRoot: string,
  buildToolsOverride?: string,
): AndroidInputBuildPaths {
  const pins = resolveAndroidSdkPins(repoRoot, buildToolsOverride);
  return {
    buildTools: join(sdk, "build-tools", pins.buildTools),
    androidJar: join(sdk, "platforms", pins.platform, "android.jar"),
  };
}

/** Every file under `directory` whose name ends with `extension`, as absolute paths. */
function files(directory: string, extension: string, recursive: boolean): string[] {
  return readdirSync(directory, { recursive })
    .map(name => name.toString())
    .filter(name => name.endsWith(extension))
    .map(name => join(directory, name));
}

function main(): void {
  const { values } = parseArgs({ options: {
    out: { type: "string" },
    "bundle-id": { type: "string", default: "com.acacia.audio.input" },
    "package-only": { type: "boolean", default: false },
  } });
  if (process.env.ACACIA_BENCH_RUN !== undefined) throw new Error("Mobile builds are forbidden during benchmark execution");
  const bundle = values["bundle-id"];
  if (!/^[a-z][a-z0-9]*(\.[a-z][a-z0-9]*)+$/.test(bundle)) throw new Error("Invalid dedicated application ID");

  const sdk = process.env.ANDROID_HOME;
  const ndk = process.env.ANDROID_NDK_HOME;
  const java = process.env.JAVA_HOME;
  if (!sdk || !ndk || !java) throw new Error("Set ANDROID_HOME, ANDROID_NDK_HOME, and JAVA_HOME.");
  const root = import.meta.dirname;
  const repoRoot = resolve(root, "../../../../..");
  const target = resolve(values.out ?? join(root, "target"));
  const build = join(target, "apk");
  const classes = join(build, "classes");
  const payload = join(build, "payload");
  const libraries = join(payload, "lib", "arm64-v8a");
  for (const directory of [classes, libraries]) mkdirSync(directory, { recursive: true });
  const host = process.platform === "darwin" ? "darwin-x86_64" : "linux-x86_64";
  const clang = join(ndk, "toolchains", "llvm", "prebuilt", host, "bin", "aarch64-linux-android26-clang");
  const { buildTools, androidJar } = resolveAndroidInputBuildPaths(sdk, repoRoot, process.env.ANDROID_BUILD_TOOLS);
  const environment = {
    ...process.env,
    CARGO_TARGET_DIR: target,
    CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER: clang,
    RUSTFLAGS: "-C link-arg=-Wl,-z,max-page-size=16384",
  };

  function run(command: string[], cwd = root): void {
    const result = spawnSync(command[0], command.slice(1), { cwd, env: environment, stdio: "inherit" });
    if (result.status !== 0) throw new Error(`Failed: ${command[0]}`);
  }

  if (!values["package-only"]) {
    run(["cargo", "build", "--locked", "--offline", "--target", "aarch64-linux-android"]);
  }
  copyFileSync(join(target, "aarch64-linux-android", "debug", "libacacia_audio_android_input.so"), join(libraries, "libacacia_audio_android_input.so"));
  const audioJava = files(resolve(root, "../../../platform/android/com/acacia/audio"), ".java", false);
  run([join(java, "bin", "javac"), "--release", "8", "-classpath", androidJar, "-d", classes, "ProbeActivity.java", "DeviceConnection.java", "MidiProbeDevice.java", ...audioJava]);
  const compiled = files(classes, ".class", true);
  run([join(buildTools, "d8"), "--min-api", "26", "--lib", androidJar, "--output", payload, ...compiled]);
  const unsigned = join(build, "unsigned.apk");
  const resources = join(build, "resources.zip");
  const manifest = join(build, "AndroidManifest.xml");
  writeFileSync(manifest, readFileSync(join(root, "AndroidManifest.xml"), "utf8")
    .replace('package="com.acacia.audio.input"', `package="${bundle}"`)
    .replace('android:name=".MidiProbeDevice"', 'android:name="com.acacia.audio.input.MidiProbeDevice"')
    .replace('android:name=".ProbeActivity"', 'android:name="com.acacia.audio.input.ProbeActivity"'));
  run([join(buildTools, "aapt2"), "compile", "--dir", "res", "-o", resources]);
  run([join(buildTools, "aapt2"), "link", "-I", androidJar, "--manifest", manifest, "-o", unsigned, resources]);
  run([join(java, "bin", "jar"), "uf", unsigned, "-C", payload, "."]);
  const apk = join(target, "audio-input-checks.apk");
  run([join(buildTools, "zipalign"), "-f", "-P", "16", "4", unsigned, apk]);
  const key = join(build, "debug.keystore");
  if (!existsSync(key)) {
    run([join(java, "bin", "keytool"), "-genkeypair", "-keystore", key, "-storepass", "android", "-keypass", "android", "-alias", "androiddebugkey", "-keyalg", "RSA", "-validity", "365", "-dname", "CN=Acacia Audio Test", "-noprompt"]);
  }
  run([join(buildTools, "apksigner"), "sign", "--ks", key, "--ks-pass", "pass:android", "--key-pass", "pass:android", apk]);
  console.log(apk);
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(import.meta.filename)) {
  main();
}
