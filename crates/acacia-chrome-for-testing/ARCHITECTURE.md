# acacia-chrome-for-testing

Names the browser every browser test drives: Chrome for Testing at the
version `.config/dev-tools.toml` pins, found through
`ACACIA_CHROME_FOR_TESTING_PATH` and held to that pin.

Package: none. Zone: tooling.

## Responsibilities

- Owns the pin lookup, the path variable and the launch flags every caller
  passes. Installs nothing and searches nothing: `just vendor tools`
  fetches the pinned build into the local folder the worktrees share,
  `acacia_local_env` in `.config/just/local-env` exports the variable, and
  the Fedora image sets it in `containers/fedora/Containerfile`.
- Depends on no workspace crate outside its tests: it is in the utility
  set of `acacia-dev-policy`'s `ci_tools_do_not_link_engine_crates`.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `version`, `locate`, `chrome_for_testing`, `Missing`, `PATH_ENV` and the flag sets |

## Key types

- `version`: the pin, read from `.config/dev-tools.toml`, which the crate
  embeds with `include_str!`, so a pin change rebuilds every caller.
- `locate` and `chrome_for_testing`: turn a value of `PATH_ENV` into an
  absolute executable path after running it with `--version` and matching
  `Google Chrome for Testing <version>` exactly.
- `Missing`: `NotConfigured` when the variable is unset (the host has no
  browser), `Misconfigured` with the path and what it reported otherwise.
  Callers treat the first as unavailable and the second as a failure.
- `CREDENTIAL_ISOLATION_ARGS`: keep the browser's credentials in its own
  profile, away from the macOS keychain and the Linux keyring.
  `HARDWARE_WEBGPU_ARGS`: on Linux, run WebGPU on Vulkan instead of the
  SwiftShader fallback adapter; empty elsewhere.

## Invariants and decisions

1. A test never measures some other browser: a bare name is made absolute
   rather than looked up on `PATH`, and any version other than the pin is
   `Misconfigured`.
2. The pin is parsed as a flat `key = "value"` line; a missing pin panics,
   since every caller depends on it.

## Dependencies

- No workspace or external dependencies; in tests
  `acacia-process-supervisor`, which writes the fake browsers they run, and
  `tempfile`.
- Dependents: `acacia-browser-test-support`, `acacia-web-bundle-server`
  (`browser`), `acacia-dev-probe` (the `chrome-for-testing` probe) and
  `acacia-dev-check` (`just check toolchain`).

## Testing

- Unit tests in `src/tests/lib/mod.rs` cover pin parsing and each
  `Missing` case, with stand-in executables.
- Steps: `breadth.acacia-chrome-for-testing`.

## Entry points

- `chrome_for_testing`, called by the `just probe chrome-for-testing`
  recipe through `acacia-dev-probe`.
