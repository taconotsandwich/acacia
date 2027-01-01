# NodeComponent authored compiler diagnostics
[private, group("macro-diagnostics")]
[metadata("id=quality.node-component-diagnostics", "timeout=600", "host=any", "kind=libtest")]
quality-node-component-diagnostics:
    env -u TRYBUILD cargo test --locked -p acacia-node --no-default-features --features std --test node_component_diagnostics

# Rust scripting authored compiler diagnostics
[private, group("macro-diagnostics")]
[metadata("id=quality.scripting-diagnostics", "timeout=600", "host=any", "kind=libtest")]
quality-scripting-diagnostics:
    env -u TRYBUILD cargo test --locked -p acacia-script-rs --no-default-features --features std,plugin --test scripting_diagnostics

# Input controls macro compiler diagnostics
[private, group("macro-diagnostics")]
[metadata("id=quality.input-controls-diagnostics", "timeout=600", "host=per-host", "kind=libtest")]
quality-input-controls-diagnostics:
    env -u TRYBUILD cargo test --locked -p acacia-input --no-default-features --features action-maps --test controls_diagnostics

# active toolchain and tool pins
[private, group("quality")]
[metadata("id=quality.toolchain-pins", "timeout=300", "host=dev-only-host", "needs=cargo-deny,cargo-hack,cargo-llvm-cov,cargo-machete,cargo-mutants,cargo-nextest,chrome-for-testing,dotnet,kani,mdbook,miri,node,sccache")]
quality-toolchain-pins:
    cargo run -p acacia-dev-check --locked -- check toolchain

# workspace dependency boundary contract
[private, group("quality")]
[metadata("id=quality.dependency-contract", "timeout=1200", "host=dev-only-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
quality-dependency-contract:
    cargo nextest run --no-fail-fast -p acacia-dev-policy --test integration --locked -- dependency_contract::

# managed ABI generated-artifact parity
[private, group("fast"), group("quality")]
[metadata("id=quality.managed-abi-contract", "timeout=300", "host=dev-only-host", "resource=acacia-bindgen-bin", "kind=nextest", "needs=cargo-nextest,node")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
quality-managed-abi-contract:
    cargo nextest run --no-fail-fast -p acacia-bindgen --test integration --locked -- managed_abi_contract::

# managed effect identifiers and defaults against the audio runtime
[private, group("quality")]
[metadata("id=quality.audio-parameters", "timeout=600", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet")]
quality-audio-parameters:
    cargo test --locked -p acacia-audio-ffi --features dimension-2d,dimension-3d,convolution --test integration -- audio_parameters::

# Wwise parity scenarios against the audio runtime
[private, group("quality")]
[metadata("id=quality.audio-parity", "timeout=900", "host=per-host", "kind=libtest")]
quality-audio-parity:
    cargo test --locked -p acacia-audio-event --lib --features dimension-3d -- event::runtime::tests::parity::

# runtime and game package warnings
[private, group("quality")]
[metadata("id=quality.warnings-runtime-clean", "timeout=1800", "host=per-host")]
quality-warnings-runtime-clean:
    just lint runtime

# editor warnings
[private, group("quality")]
[metadata("id=quality.warnings-editor", "timeout=1800", "host=dev-only-host")]
quality-warnings-editor:
    just lint editor

# cargo-machete unused-dependency gate
[private, group("quality")]
[metadata("id=quality.cargo-machete", "timeout=300", "host=any-dev-only-host", "needs=cargo-machete")]
quality-cargo-machete:
    just deps unused

# committed Cargo.lock files match their manifests
[private, group("quality")]
[metadata("id=quality.lockfiles", "timeout=600", "host=any")]
quality-lockfiles:
    just deps lockfiles

# shipped player copyleft gate
[private, group("quality")]
[metadata("id=quality.engine-copyleft", "timeout=600", "host=any-dev-only-host")]
quality-engine-copyleft:
    just deps copyleft

# cargo-deny supply-chain policy
[private, group("quality")]
[metadata("id=quality.cargo-deny", "timeout=600", "host=any-dev-only-host", "needs=cargo-deny")]
quality-cargo-deny:
    just deps deny

# every counted mutant of the pinned render scope caught
[private, group("quality")]
[metadata("id=quality.mutation-score", "timeout=3600", "host=dev-only-host", "needs=cargo-mutants")]
quality-mutation-score:
    just prove mutants render --engine-profile acacia-rendering

# NativeAOT compile-and-link of the managed boundary
[private, group("quality")]
[metadata("id=quality.nativeaot-link", "timeout=1800", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet")]
quality-nativeaot-link:
    cargo test --locked -p acacia-scripting-build --test integration nativeaot_engine::engine_publishes_through_nativeaot -- --ignored --exact

# C# formatting and managed lint
[private, group("quality")]
[metadata("id=quality.dotnet-lint", "timeout=300", "host=any-dev-only-host", "resource=dotnet-output", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
quality-dotnet-lint: fast-dotnet-tool-restore
    just lint dotnet
