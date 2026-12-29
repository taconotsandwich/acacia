import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";

import { resolveAndroidInputBuildPaths } from "./android-input/build.ts";
import { readDevToolPin, resolveAndroidSdkPins } from "./mobile-benchmark.ts";

const workspaceRoot = resolve(import.meta.dirname, "../../../..");

function withTempRepo(devToolsToml: string, run: (root: string) => void): void {
  const root = mkdtempSync(join(tmpdir(), "acacia-mobile-bench-"));
  try {
    mkdirSync(join(root, ".config"), { recursive: true });
    writeFileSync(join(root, ".config", "dev-tools.toml"), devToolsToml, "utf8");
    run(root);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

test("resolveAndroidSdkPins reads android-platform and android-build-tools from .config/dev-tools.toml", () => {
  const platform = readDevToolPin(workspaceRoot, "android-platform");
  const buildTools = readDevToolPin(workspaceRoot, "android-build-tools");
  assert.match(platform, /^android-[0-9]+(\.[0-9]+)*$/);
  assert.match(buildTools, /^[0-9]+(\.[0-9]+)+$/);

  const pins = resolveAndroidSdkPins(workspaceRoot);
  assert.deepEqual(pins, {
    platform,
    buildTools,
    label: `${platform}/build-tools-${buildTools}`,
  });

  withTempRepo(
    '# pinned tool versions\nandroid-platform = "android-99.4"\nandroid-build-tools = "99.1.2"\n',
    (root) => {
      assert.deepEqual(resolveAndroidSdkPins(root), {
        platform: "android-99.4",
        buildTools: "99.1.2",
        label: "android-99.4/build-tools-99.1.2",
      });
      assert.deepEqual(resolveAndroidSdkPins(root, "99.9.0"), {
        platform: "android-99.4",
        buildTools: "99.9.0",
        label: "android-99.4/build-tools-99.9.0",
      });
      assert.deepEqual(resolveAndroidSdkPins(root, "   "), {
        platform: "android-99.4",
        buildTools: "99.1.2",
        label: "android-99.4/build-tools-99.1.2",
      });
    },
  );
});

test("readDevToolPin rejects missing or empty entries in .config/dev-tools.toml", () => {
  withTempRepo('android-platform = ""\n# android-build-tools = "37.0.0"\n', (root) => {
    assert.throws(() => readDevToolPin(root, "android-platform"), /android-platform/);
    assert.throws(() => readDevToolPin(root, "android-build-tools"), /android-build-tools/);
  });
});

test("android-input build resolves android.jar and build-tools from .config/dev-tools.toml", () => {
  withTempRepo('android-platform = "android-41.1"\nandroid-build-tools = "41.2.0"\n', (root) => {
    const paths = resolveAndroidInputBuildPaths("/fake/sdk", root);
    assert.deepEqual(paths, {
      buildTools: join("/fake/sdk", "build-tools", "41.2.0"),
      androidJar: join("/fake/sdk", "platforms", "android-41.1", "android.jar"),
    });
    const overridden = resolveAndroidInputBuildPaths("/fake/sdk", root, "41.9.0");
    assert.deepEqual(overridden, {
      buildTools: join("/fake/sdk", "build-tools", "41.9.0"),
      androidJar: join("/fake/sdk", "platforms", "android-41.1", "android.jar"),
    });
  });
});

test("mobile-benchmark.ts runs its CLI entrypoint when invoked directly", () => {
  const result = spawnSync(process.execPath, [join(import.meta.dirname, "mobile-benchmark.ts"), "bad-platform"], {
    encoding: "utf8",
  });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /unknown mobile benchmark platform/);
});
