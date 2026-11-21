import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

const { values } = parseArgs({ options: {
  device: { type: "boolean", default: false },
  identity: { type: "string" },
  profile: { type: "string" },
  out: { type: "string" },
  "bundle-id": { type: "string", default: "com.acacia.audio.checks" },
} });
if (values.device !== Boolean(values.identity && values.profile) ||
    (!values.device && (values.identity || values.profile))) {
  throw new Error("Device builds require --device --identity <signing identity> --profile <mobileprovision>");
}
if (process.env.ACACIA_BENCH_RUN !== undefined) throw new Error("Mobile builds are forbidden during benchmark execution");
const root = import.meta.dirname;
const target = resolve(values.out ?? join(root, "target"));
const bundle = values["bundle-id"];
if (!/^[a-z][a-z0-9]*(\.[a-z][a-z0-9]*)+$/.test(bundle)) throw new Error("Invalid dedicated application ID");
const sdkName = values.device ? "iphoneos" : "iphonesimulator";
const rustTarget = values.device ? "aarch64-apple-ios" : "aarch64-apple-ios-sim";
const app = join(target, ...(values.device ? ["device"] : []), "AudioChecks.app");
mkdirSync(app, { recursive: true });
const env = { ...process.env, CARGO_TARGET_DIR: target, IPHONEOS_DEPLOYMENT_TARGET: "15.0" };
function run(command: string[], overrides: Record<string, string> = {}): void {
  const result = spawnSync(command[0], command.slice(1), { cwd: root, env: { ...env, ...overrides }, stdio: "inherit" });
  if (result.status !== 0) throw new Error(`Failed: ${command[0]}`);
}
function output(command: string[]): string {
  return execFileSync(command[0], command.slice(1), { cwd: root, env, stdio: ["ignore", "pipe", "inherit"] }).toString().trim();
}
const sdk = output(["xcrun", "--sdk", sdkName, "--show-sdk-path"]);
run(["cargo", "build", "--locked", "--offline", "--target", rustTarget]);
run(["xcrun", "swiftc", "-target", `arm64-apple-ios15.0${values.device ? "" : "-simulator"}`, "-sdk", sdk,
  "-module-cache-path", join(target, "swift-module-cache"),
  "-parse-as-library", "-import-objc-header", "Probe.h", "Probe.swift",
  join(target, rustTarget, "debug/libacacia_audio_ios_checks.a"),
  "-framework", "UIKit", "-framework", "AVFAudio", "-framework", "AudioToolbox",
  "-framework", "CoreAudio", "-o", join(app, "AudioChecks")], { SDKROOT: sdk });
writeFileSync(join(app, "Info.plist"), `<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>AudioChecks</string>
<key>CFBundleIdentifier</key><string>${bundle}</string>
<key>CFBundleName</key><string>AudioChecks</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleSupportedPlatforms</key><array><string>${values.device ? "iPhoneOS" : "iPhoneSimulator"}</string></array>
<key>LSRequiresIPhoneOS</key><true/>
<key>MinimumOSVersion</key><string>15.0</string>
<key>NSMicrophoneUsageDescription</key><string>Validate audio capture across interruptions.</string>
<key>UILaunchScreen</key><dict/>
<key>UIApplicationSceneManifest</key><dict>
<key>UIApplicationSupportsMultipleScenes</key><false/>
<key>UISceneConfigurations</key><dict>
<key>UIWindowSceneSessionRoleApplication</key><array><dict>
<key>UISceneConfigurationName</key><string>AudioChecks</string>
<key>UISceneClassName</key><string>UIWindowScene</string>
<key>UISceneDelegateClassName</key><string>ProbeScene</string>
</dict></array></dict></dict>
</dict></plist>`);
const signing = ["codesign", "--force", "--sign", values.identity ?? "-"];
if (values.profile) {
  const profile = join(target, "device", "profile.plist");
  const entitlements = join(target, "device", "entitlements.plist");
  run(["security", "cms", "-D", "-i", values.profile, "-o", profile]);
  const prefix = output(["plutil", "-extract", "ApplicationIdentifierPrefix.0", "raw", "-o", "-", profile]);
  run(["plutil", "-extract", "Entitlements", "xml1", "-o", entitlements, profile]);
  run(["plutil", "-replace", "application-identifier", "-string", `${prefix}.${bundle}`, entitlements]);
  run(["plutil", "-replace", "keychain-access-groups", "-json", JSON.stringify([`${prefix}.${bundle}`]), entitlements]);
  copyFileSync(values.profile, join(app, "embedded.mobileprovision"));
  signing.push("--entitlements", entitlements);
}
run([...signing, app]);
run(["codesign", "--verify", "--strict", app]);
console.log(app);
