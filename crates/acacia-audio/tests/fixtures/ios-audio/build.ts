import { copyFileSync, mkdirSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";

const { values } = parseArgs({ options: {
  device: { type: "boolean", default: false },
  identity: { type: "string" },
  profile: { type: "string" },
} });
if (values.device !== Boolean(values.identity && values.profile) ||
    (!values.device && (values.identity || values.profile))) {
  throw new Error("Device builds require --device --identity <signing identity> --profile <mobileprovision>");
}
const root = import.meta.dir;
const target = join(root, "target");
const sdkName = values.device ? "iphoneos" : "iphonesimulator";
const rustTarget = values.device ? "aarch64-apple-ios" : "aarch64-apple-ios-sim";
const app = join(target, ...(values.device ? ["device"] : []), "AudioChecks.app");
mkdirSync(app, { recursive: true });
const env = { ...process.env, CARGO_TARGET_DIR: target, IPHONEOS_DEPLOYMENT_TARGET: "15.0" };
async function run(command: string[], overrides: Record<string, string> = {}): Promise<void> {
  const child = Bun.spawn(command, { cwd: root, env: { ...env, ...overrides }, stdout: "inherit", stderr: "inherit" });
  if (await child.exited !== 0) throw new Error(`Failed: ${command[0]}`);
}
async function output(command: string[]): Promise<string> {
  const child = Bun.spawn(command, { cwd: root, env, stdout: "pipe", stderr: "inherit" });
  const result = (await new Response(child.stdout).text()).trim();
  if (await child.exited !== 0) throw new Error(`Failed: ${command[0]}`);
  return result;
}
const sdk = await output(["xcrun", "--sdk", sdkName, "--show-sdk-path"]);
await run(["cargo", "build", "--locked", "--offline", "--target", rustTarget]);
await run(["xcrun", "swiftc", "-target", `arm64-apple-ios15.0${values.device ? "" : "-simulator"}`, "-sdk", sdk,
  "-module-cache-path", join(target, "swift-module-cache"),
  "-parse-as-library", "-import-objc-header", "Probe.h", "Probe.swift",
  join(target, rustTarget, "debug/libacacia_audio_ios_checks.a"),
  "-framework", "UIKit", "-framework", "AVFAudio", "-framework", "AudioToolbox",
  "-framework", "CoreAudio", "-o", join(app, "AudioChecks")], { SDKROOT: sdk });
await Bun.write(join(app, "Info.plist"), `<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>AudioChecks</string>
<key>CFBundleIdentifier</key><string>com.acacia.audio.checks</string>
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
  await run(["security", "cms", "-D", "-i", values.profile, "-o", profile]);
  const prefix = await output(["plutil", "-extract", "ApplicationIdentifierPrefix.0", "raw", "-o", "-", profile]);
  await run(["plutil", "-extract", "Entitlements", "xml1", "-o", entitlements, profile]);
  await run(["plutil", "-replace", "application-identifier", "-string", `${prefix}.com.acacia.audio.checks`, entitlements]);
  await run(["plutil", "-replace", "keychain-access-groups", "-json", JSON.stringify([`${prefix}.com.acacia.audio.checks`]), entitlements]);
  copyFileSync(values.profile, join(app, "embedded.mobileprovision"));
  signing.push("--entitlements", entitlements);
}
await run([...signing, app]);
await run(["codesign", "--verify", "--strict", app]);
console.log(app);
