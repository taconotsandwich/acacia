# acacia-dev-policy

The workspace's policy tests and Rust naming checks: the dependency contract
between crates, the source-text ratchet, warning-recipe coverage, crate
architecture docs, Rust naming and public-API list checks, and tests of the
shell scripts behind `just check` and the step runner.

Package: none. Zone: dev.

## Responsibilities

- Owns the `dependency_contract` check: tests that read `cargo metadata`
  and `cargo tree` and fail on a forbidden edge between workspace crates
  (the edges are listed under Invariants).
- Ratchets tests that inspect repository source as text: their call sites
  may shrink against `LEGACY_SOURCE_TEXT_TESTS`, never grow.
- Holds every workspace member to an `ARCHITECTURE.md` beside its
  `Cargo.toml` in the template of
  `.agents/skills/acacia-change/SKILL.md`, and allows none elsewhere
  under `crates/`.
- Runs the scripts in `.config/just/` and `.config/vendor/` against
  temporary checkouts with stub tools, so a script change is tested
  without a real toolchain run.
- Checks C ABI spelling (`crates/*/api/*.toml`), 2D/3D crate/module names,
  acronyms, `#[deprecated]`, vague error variants, `rust.script-doc-hidden`,
  `rust.facade-script-items`, `.config/rust-public-api.tsv`, `script-surface-audit`.

## Layout

| Module | Responsibility |
|---|---|
| `src/naming_policy` | public acronym spelling (`acronym`), C ABI spelling (`c_abi`), 2D/3D crate/module names (`dimension_names`), `#[deprecated]` ban (`deprecated`), vague error variants (`vague_error_variant`), derive attributes and struct field order (`derive_attributes`), crate-to-assembly map and feature sets derived from the catalog and the test-only script crates (`script_crates`), `pub mod script` discovery and no-glob validation (`script_module`), `pub type` alias expansion (`type_alias`), script-module seed report (`script_seed`), opt-in closure (with `Self` projections, `bitflags::iter::*` and a same-crate `engine` seal named as a bound), world-type privacy, and `#[doc(hidden)]` checks (`script_surface_audit/{mod,closure,doc_hidden}`; `doc_hidden` also runs in `run_all_rules`), the facade's by-name modules carrying every item of the `script` modules they draw from that it does not re-export whole (`facade_modules`), and `.config/rust-public-api.tsv` generation and freshness (`rust_public_api`, parser in `rust_public_api/parser`, which names the types each `...ScriptExt` trait extends, type-only `glam` rows in `rust_public_api/glam_types`) |
| `src/bin/naming_policy.rs` | Reporting, check, `rust-public-api` freshness, `script-seed`, and `script-surface-audit` CLI (`naming-policy`) |
| `src/tests/dependency_contract` | The editor app never reaches `acacia-script-host` through `acacia-editor-runtime` (in-process play), `acacia-editor-cli` never reaches it at all (`acacia-play-child` is the positive control), `acacia-import-worker` builds never reach any `*-shader-aot` crate (`acacia-import/shader-compiler` is the positive control), `acacia-play-child` normal dependencies never reach `acacia-shader-aot`, `acacia-rendering-shader-aot` or any `*-shader-aot` crate (`acacia-build` is the positive control), and `acacia-play-child` with `project-tests` and every `editor-package-*` feature leaves `acacia-node/node-references` and `acacia-runtime/input-maps` off until those switches are enabled, and `acacia-runtime` and `acacia` with every engine package leave `SWITCHED_FEATURES` (submit validation, image codecs, the window backends and accessibility) out of a game that turned them off |
| `src/tests/naming_policy` | Unit tests of every `naming_policy` rule, catalog feature derivation, `glam` inclusion, `script_surface_audit`, and the public-API, alias, and seed parsers; `acronym/` holds the acronym spelling tests; `facade_modules` also holds the real facade to its rule |
| `src/tests/backend_features` | `acacia-video-vulkan` leaves `acacia-gpu` on its native backend: its feature tree never turns on the `wgpu` feature |
| `src/tests/source_text_ratchet` | A `syn` walk of every workspace `.rs` file that finds test call sites reading source through `include_str!`, compared with the ledger in `src/tests/source_text_ratchet/ledger.rs`; `child_stdio` requires every test-reachable child of `current_exe` started by `spawn` or `status` to set stdin, stdout and stderr |
| `src/tests/warnings` | Expands `_lint-runtime`, `_lint-editor`, `_lint-dev` and `_lint-cli` with `just --dry-run` and checks they cover every workspace package outside `EXCLUDED_PACKAGES` and every gated target |
| `tests/integration/dependency_contract` | The cross-crate edges, the `boundaries` table (forbidden direct dependencies per crate and the dependencies a feature switches on), the dimension rules (`dimensions`, `dimension_taxonomy`, `dimension_hubs`) and the dev tool closure (`ci_tools`); `workspace_graph` loads the metadata once |
| `tests/integration/run_steps`, `tests/integration/line_endings.rs` | `.config/just/run-steps` over the catalog in `tests/fixtures/run_steps`: tiers, filters, engine profiles (`--engine-profile`, the core default, `profile=full`, rewritten recipes, dotnet defines and left-out reasons), timeouts and the cargo lock waits and cargo, MSBuild and player builds they leave out, process-group stops, jobs, the lock, setup, environment, build groups freed after their last step (interrupts too), a folder under another process's flock left to it and freed when it lets go, a check's own shared lock on its folders until it frees them (a daemon, a killed check, an earlier remover), nested folders, a blocked list after an interrupt, CRLF test reports |
| `tests/integration/host_profile.rs` | `.config/just/host-profile`: ratios from the local check settings, cgroup limits, explicit settings files, the Windows jobserver |
| `tests/integration/local_env`, `tests/integration/local_tools` | `.config/just/local-env` puts receipted pinned tools from the checkout's local folder first on the path, names that folder to what a recipe starts and names a receipted libclang and its resource folder to bindgen (`LIBCLANG_PATH`, `-resource-dir` in `BINDGEN_EXTRA_CLANG_ARGS`) without touching the path, a receipted Android SDK root to the Android build (`ANDROID_HOME`), a receipted Temurin JDK to its Gradle (`JAVA_HOME`), a receipted Gradle home to the wrapper (`GRADLE_USER_HOME`) and a receipted Android Gradle plugin repository to that home's init script (`ACACIA_ANDROID_MAVEN_REPOSITORY`), over a host's own like the .NET root; `.config/cargo/pkg-config` adds the folder's sysroot after the host's pkgconfig folders; `.config/vendor/tools.cmake` fetches the tools from a `file://` mirror, unpacks only libclang and, in a folder of its own, the clang and clang++ drivers, each with the builtin headers, from the LLVM release, builds nasm, whose license it keeps, and valgrind from source on Linux with the host cc while macOS source builds keep Apple clang (elsewhere valgrind is its headers alone, under the same receipt), builds qemu-system-aarch64 on Linux from its source with the pinned ninja (a build input the `.env` path leaves out), the pinned dtc source as its `subprojects/dtc` and the pinned wheel file in its `python/wheels`, so configure runs offline, lays the pinned Android NDK, platform and build-tools out as one SDK root, with the package.xml sdkmanager would write for the platform and the build-tools and the Android SDK License file the user accepted, unpacks Temurin's JDK once its release file names the pin, lays the Gradle the Android wrapper pins out as the Gradle home that wrapper reads, with the init script that makes that repository a build's only one, and lays every file `.config/vendor/android-gradle-plugin.tsv` lists out as one Maven repository on Linux x64, and writes receipts; `.config/vendor/cmake.sh` bootstraps the pinned CMake |
| `tests/integration/coverage.rs`, `tests/integration/prove.rs`, `tests/integration/profile.rs`, `tests/integration/require_produced.rs`, `tests/integration/managed_native_ffi.rs` | `.config/just/coverage.just`, `.config/just/prove.just`, `.config/just/profile`, `.config/just/require-produced`, `.config/just/managed-native-ffi` and `.config/just/managed-editor-ffi` |
| `tests/integration/architecture_docs.rs`, `tests/integration/zones.rs` | Every member from `cargo metadata`: the doc exists, its first line is `# <package name>`, its one Package line names the package ids from `crates/acacia-engine-packages/catalog/packages.toml` and the zone `zones` reaches it in, its `## ` headings follow the template order, it has at most 150 lines and cites no file line |
| `tests/integration/lockfiles.rs` | Every committed `Cargo.lock` outside the workspace pins a package the workspace's `Cargo.lock` also holds at a version pinned there |
| `tests/integration/compile_time_roots.rs` | Every runtime- and tooling-zone target but test, bench and example targets, through `source_modules::walk` and outside test-only code, names `env!("CARGO_MANIFEST_DIR")` only inside an `include_*!` or in `acacia-paths`, which resolves the engine source root |
| `tests/integration/lit2d_producers.rs` | Per-crate inventory of shipped non-test targets naming `SPRITE_NORMAL_FORMAT`/`SPRITE_NORMAL_TARGET` or `RenderDrawContributor2D::new`, plus `blend: None` on direct and local-helper `SPRITE_NORMAL_FORMAT` `ColorTargetState` builders |

## Key types

- `workspace_graph::non_dev_closure`: the transitive closure of a crate
  over normal and build edges, with the path to each member for failure
  messages. Development edges are left out, so a test-only dependency
  never counts against a boundary.
- `DIMENSION_HUBS`: the two crates (`acacia-build`,
  `acacia-editor-manifest`) allowed to enable both dimensions of one
  dependency outside a gate, each with its reason.
- `TOOLS` and `UTILITIES` (`ci_tools.rs`): the dev tool crates and the
  utility crates they may link.
- `LEGACY_SOURCE_TEXT_TESTS`: exact path and test identities of the
  source-text tests that predate the ratchet.
- `RUNTIME_ROOTS` and `TOOL_ROOTS` (`tests/integration/zones.rs`):
  the crates the zones are reached from. Runtime is reached from
  `RUNTIME_ROOTS` through normal edges, tooling from either set through
  normal or build edges, and every other member is dev.

## Invariants and decisions

1. `dependency_contract` enforces, over non-development edges:
   `acacia-api-desc` reaches no first-party crate; `acacia-ui-api` has an
   exact direct set and a bounded closure; `acacia-ui-controls` and
   `acacia-audio-plugin-api` declare no dependency; `acacia-physics2d` and
   `acacia-physics3d` reach no Rapier crate.
2. `acacia-zone` reaches no render, GPU, audio (except
   `acacia-audio-plugin-api`) or physics crate, and takes `parry2d` and
   `parry3d` optional, pinned, with only `alloc` and `required-features`;
   `acacia-zone-editor` declares no render, gizmos, post, material,
   environment or audio crate.
3. Runtime-facing crates (`acacia`, `acacia-runtime`, `acacia-app`,
   `acacia-boot`, `acacia-render`, `acacia-ui` and others) neither declare
   nor reach `acacia-editor`, `acacia-editor-host` or `acacia-editor-app`;
   nothing depends on `acacia-editor-app`. `acacia-editor-host` stays
   frontend-neutral: no Slint, winit, skia or femtovg dependency, no
   `acacia-runtime` feature that reaches `acacia-winit`, and no `slint`,
   `winit` or `acacia_winit` identifier in its sources.
4. `acacia-editor-mcp` never declares `acacia-editor`, its tests included: it
   reaches the editor over its socket alone.
5. A crate in `TOOLS` links nothing outside `TOOLS` and `UTILITIES`, each
   resolved alone with `cargo tree`, because the workspace resolve unifies
   benchmark features that build engine workloads. A utility is a leaf,
   except `acacia-process-supervisor` on `acacia-file-lock`.
6. Dimensions: a `dimension-2d` or `dimension-3d` gate forwards only its
   own dimension; only a `DIMENSION_HUBS` crate enables both dimensions of
   one dependency outside a gate, and a hub that does not fails;
   `acacia-navigation` selects no dimension; a crate committed to one
   dimension never pulls in the other, by dependency or default features.
   The taxonomy reads the real dependency and feature tables, never
   feature names.
7. `boundaries` holds as data the names and prefixes a graph, UI core,
   runtime or scripting crate must not declare as a normal or build
   dependency, and what the shader's `authoring` and `graph-authoring`
   features switch on, from the one `cargo metadata` run. It also holds
   that the UI API descriptor names no graph authoring type.
8. The `cargo tree` tests in `src/tests/dependency_contract` and
   `src/tests/backend_features` first run a positive control that must
   show the edge, so they cannot pass by seeing nothing.
9. The ledger holds sorted, unique path and test identities. Replacing a
   source inspection with a behavior test retires its entry, even when
   the test keeps its name. A test that reaches a production API which
   embeds source does not count: a public non-test function, or a public
   constant or static whose type holds no text. Reading a constant that
   holds the text still counts.
10. The architecture doc and compile-time root tests take the members and
    zones from a `cargo metadata` run with every feature on and every
    target, so a member reached only through a platform dependency keeps
    its zone. Each collects every problem and fails once with the list.

## Dependencies

- Normal: `acacia-dev-support`, `acacia-engine-packages`, `cargo_metadata`,
  `syn`, `toml`.
- Dev-dependencies: `acacia-dev-catalog` (`CargoInventory`,
  `FeaturePredicate` and `rows::EXCLUDED_PACKAGES` for warning gates,
  `source_modules` for the ratchet and the compile-time root test), `serde_json`,
  `acacia-process-supervisor` (`write_executable` for fake tools), `tempfile`.
- The tests run `cargo`, `just` and `bash` on the host.
- Listed in `TOOLS`, so its normal and build closure is held to the dev
  tool set by its own `ci_tools_do_not_link_engine_crates`.
- Dependents: none.

## Testing

- `src/tests/` holds the library tests; `tests/integration/main.rs` is the
  one integration binary. `coverage`, `profile`, `prove`, `require_produced`
  and `run_steps` build on Unix only. `tests/fixtures/run_steps` is a just
  catalog whose steps record what they did in `$RUN_STEPS_STATE`.
- Steps: `fast.dev-tests-policy` (the whole crate),
  `quality.dependency-contract` (integration `dependency_contract::`) and
  `fast.windows-jobserver`, which runs
  `host_profile::native_jobserver_preserves_arguments_and_shares_its_pool`
  by exact name. `fast.dev-cli-clippy` lints it. In
  `NAMED_STEP_PACKAGES`, so it has no breadth step.
- `architecture_docs::every_workspace_member_has_a_template_architecture_doc`
  holds every member's `ARCHITECTURE.md` to the template; a red run names
  each missing, misplaced or misshapen doc on its own line.

## Entry points

- Library `naming_policy`, the `naming-policy` binary (`src/bin/naming_policy.rs`),
  the library test target, and `tests/integration/main.rs`.
