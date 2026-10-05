# NodeComponent authored compiler diagnostics
[group("macro-diagnostics"), group("mac"), group("linux"), group("all")]
[metadata("id=quality.node-component-diagnostics", "timeout=600", "host=unix-desktop", "kind=libtest")]
[env("CARGO_INCREMENTAL", "0")]
[env("CARGO_BUILD_JOBS", "2")]
quality-node-component-diagnostics:
    env -u CARGO_BUILD_TARGET -u TRYBUILD cargo test --locked -p acacia-node --no-default-features --features std --test node_component_diagnostics

# Rust scripting authored compiler diagnostics
[group("macro-diagnostics"), group("mac"), group("linux"), group("all")]
[metadata("id=quality.scripting-diagnostics", "timeout=600", "host=unix-desktop", "kind=libtest")]
[env("CARGO_INCREMENTAL", "0")]
[env("CARGO_BUILD_JOBS", "2")]
quality-scripting-diagnostics:
    env -u CARGO_BUILD_TARGET -u TRYBUILD cargo test --locked -p acacia-script-rs --no-default-features --features std,plugin --test scripting_diagnostics

# active toolchain and tool pins
[group("quality"), group("mac"), group("linux"), group("all")]
[metadata("id=quality.toolchain-pins", "timeout=300", "host=unix-desktop")]
quality-toolchain-pins:
    cargo run -p acacia-dev -- check toolchain

# workspace dependency boundary contract
[group("quality"), group("mac"), group("linux"), group("all")]
[metadata("id=quality.dependency-contract", "timeout=1200", "host=unix-desktop", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
quality-dependency-contract:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-dev --test integration -- dependency_contract::

# managed ABI generated-artifact parity
[group("quality"), group("mac"), group("linux"), group("all")]
[metadata("id=quality.managed-abi-contract", "timeout=300", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
quality-managed-abi-contract:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-bindgen --test integration -- managed_abi_contract::

# runtime and game package warnings
[group("quality"), group("mac"), group("linux"), group("all")]
[metadata("id=quality.warnings-runtime-clean", "timeout=1800")]
quality-warnings-runtime-clean:
    just warnings-runtime

# editor warnings
[group("quality"), group("mac"), group("linux"), group("all")]
[metadata("id=quality.warnings-editor", "timeout=1800", "host=unix-desktop")]
quality-warnings-editor:
    just warnings-editor

# cargo-machete unused-dependency gate
[group("quality"), group("mac"), group("linux"), group("all")]
[metadata("id=quality.cargo-machete", "timeout=300", "host=unix-desktop")]
quality-cargo-machete:
    just machete

# shipped player copyleft gate
[group("quality"), group("mac"), group("linux"), group("all")]
[metadata("id=quality.engine-copyleft", "timeout=600", "host=unix-desktop")]
quality-engine-copyleft:
    cargo run -p acacia-dev -- copyleft

# cargo-deny supply-chain policy
[group("quality"), group("mac"), group("linux"), group("all")]
[metadata("id=quality.cargo-deny", "timeout=600", "host=unix-desktop")]
quality-cargo-deny:
    just deny

# ratcheted workspace line-coverage floor
[group("quality"), group("mac"), group("linux"), group("all")]
[metadata("id=quality.coverage-floor", "timeout=2880", "host=unix-desktop")]
quality-coverage-floor:
    just coverage-check

# ratcheted mutation-score floor for the pinned render scope
[group("quality"), group("mac"), group("linux"), group("all")]
[metadata("id=quality.mutation-score", "timeout=600", "host=unix-desktop")]
quality-mutation-score:
    cargo run -p acacia-dev -- mutants render

# NativeAOT compile-and-link of the managed boundary
[group("quality"), group("mac"), group("linux"), group("all")]
[metadata("id=quality.nativeaot-link", "timeout=1800", "host=unix-desktop")]
quality-nativeaot-link:
    cargo run -p acacia-dev -- check nativeaot
