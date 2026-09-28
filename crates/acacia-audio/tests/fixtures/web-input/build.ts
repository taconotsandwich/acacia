import assert from "node:assert/strict";

const worklet = process.argv.includes("--worklet");
const target = worklet ? "target/worklet" : "target";
const flags = [
  "-C target-feature=+atomics,+bulk-memory,+mutable-globals",
  "-C link-arg=--shared-memory",
  "-C link-arg=--max-memory=2147483648",
  "-C link-arg=--import-memory",
  "-C link-arg=--export=__wasm_init_tls",
  "-C link-arg=--export=__tls_size",
  "-C link-arg=--export=__tls_align",
  "-C link-arg=--export=__tls_base",
].join(" ");
const environment = { ...process.env, CARGO_INCREMENTAL: "0", CARGO_TARGET_DIR: target };
const build = ["cargo", ...(worklet ? ["+nightly"] : []), "build", "--locked", "--offline", "--target", "wasm32-unknown-unknown"];
if (worklet) build.push("-Z", "build-std=std,panic_abort", "--features", "worklet");
const compiled = Bun.spawn(build, {
  cwd: import.meta.dir,
  env: worklet ? { ...environment, RUSTFLAGS: flags } : environment,
  stdout: "inherit", stderr: "inherit",
});
assert.equal(await compiled.exited, 0, "fixture compilation");
const bound = Bun.spawn([
  process.env.WASM_BINDGEN ?? "wasm-bindgen", "--target", "web",
  "--out-dir", worklet ? "target/pkg-worklet" : "target/pkg",
  `${target}/wasm32-unknown-unknown/debug/acacia_audio_web_input.wasm`,
], { cwd: import.meta.dir, stdout: "inherit", stderr: "inherit" });
assert.equal(await bound.exited, 0, "wasm-bindgen must match the fixture's pinned version");
