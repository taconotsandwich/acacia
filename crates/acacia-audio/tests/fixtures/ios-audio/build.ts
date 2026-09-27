import { mkdirSync } from "node:fs";
import { join } from "node:path";

const root = import.meta.dir;
const target = join(root, "target");
const app = join(target, "AudioChecks.app");
mkdirSync(app, { recursive: true });
const env = { ...process.env, CARGO_TARGET_DIR: target, IPHONEOS_DEPLOYMENT_TARGET: "15.0" };
async function run(command: string[], overrides: Record<string, string> = {}): Promise<void> {
  const child = Bun.spawn(command, { cwd: root, env: { ...env, ...overrides }, stdout: "inherit", stderr: "inherit" });
  if (await child.exited !== 0) throw new Error(`Failed: ${command[0]}`);
}
const sdkProcess = Bun.spawn(["xcrun", "--sdk", "iphonesimulator", "--show-sdk-path"], { stdout: "pipe", stderr: "inherit" });
const sdk = (await new Response(sdkProcess.stdout).text()).trim();
if (await sdkProcess.exited !== 0) throw new Error("iOS simulator SDK unavailable");
await run(["cargo", "build", "--locked", "--offline", "--target", "aarch64-apple-ios-sim"]);
await run(["xcrun", "swiftc", "-target", "arm64-apple-ios15.0-simulator", "-sdk", sdk,
  "-module-cache-path", join(target, "swift-module-cache"),
  "-parse-as-library", "-import-objc-header", "Probe.h", "Probe.swift",
  join(target, "aarch64-apple-ios-sim/debug/libacacia_audio_ios_checks.a"),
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
<key>LSRequiresIPhoneOS</key><true/>
<key>MinimumOSVersion</key><string>15.0</string>
<key>NSMicrophoneUsageDescription</key><string>Validate audio capture across interruptions.</string>
<key>UILaunchScreen</key><dict/>
</dict></plist>`);
await run(["codesign", "--force", "--sign", "-", app]);
console.log(app);
