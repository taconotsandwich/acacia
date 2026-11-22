# rustfmt check
[private]
[group("fast"), group("any")]
[metadata("id=fast.rustfmt", "timeout=240", "host=any")]
fast-rustfmt:
    just lint fmt

# source line cap check
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.line-cap", "timeout=900", "host=dev-only-host")]
fast-line-cap:
    just check line-cap

# unsafe keyword budget check
[private]
[group("fast"), group("any")]
[metadata("id=fast.unsafe-budget", "timeout=900", "host=any")]
fast-unsafe-budget:
    just lint unsafe

# taffy calc feature ban while LayoutTree is Send
[private]
[group("fast"), group("any")]
[metadata("id=fast.taffy-calc-off", "timeout=300", "host=any")]
fast-taffy-calc-off:
    just lint taffy

# source cyclomatic complexity check
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.complexity", "timeout=900", "host=dev-only-host")]
fast-complexity:
    cargo run -p acacia-dev-check --locked -- check complexity

# wgpu external texture ban
[private]
[group("fast"), group("host")]
[metadata("id=fast.external-texture", "timeout=900", "host=per-host")]
fast-external-texture:
    cargo run -p acacia-dev-check --locked -- external-texture

# game CLI baseline clippy
[private]
[group("fast"), group("host")]
[metadata("id=fast.game-cli-clippy", "timeout=1200", "host=per-host")]
fast-game-cli-clippy:
    just lint cli --quick

# dev tooling baseline clippy
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.dev-cli-clippy", "timeout=1200", "host=dev-only-host")]
fast-dev-cli-clippy:
    just lint dev --quick

# editor baseline clippy
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.editor-clippy", "timeout=1200", "host=dev-only-host")]
fast-editor-clippy:
    just lint editor --quick

# capability probe and UI session unit tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.dev-tests", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-probe --locked

# benchmark runner unit tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.dev-tests-bench", "timeout=3600", "host=dev-only-host", "resource=acacia-dev-test-bin", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-bench:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-bench --locked

# step catalog and bin lane guard unit tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.dev-tests-catalog", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-catalog:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-catalog --locked

# gate and package check unit tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.dev-tests-check", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-check:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-check --locked

# API site generator unit tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.dev-tests-docs", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-docs:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-docs --locked

# fixture staging unit tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.dev-tests-fixtures", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-fixtures:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-fixtures --features benchmarks --locked

# formal catalog and proof runner unit tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.dev-tests-formal", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-formal:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-formal --locked

# sample inspection unit tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.dev-tests-inspect", "timeout=3600", "host=dev-only-host", "resource=acacia-dev-test-bin", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-inspect:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-inspect --locked

# LTC table generator unit tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.dev-tests-ltc-table", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-ltc-table:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-ltc-table --locked

# workspace policy tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.dev-tests-policy", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-policy:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-policy --locked

# dev tool support unit tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.dev-tests-support", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-support:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-support --locked

# native Windows jobserver and argument boundary
[private]
[group("windows")]
[metadata("id=fast.windows-jobserver", "timeout=600", "host=windows", "kind=libtest")]
fast-windows-jobserver:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-policy --test integration host_profile::native_jobserver_preserves_arguments_and_shares_its_pool --locked -- --exact

# CLI help, version, and failure output contracts
[private]
[group("fast"), group("host")]
[metadata("id=fast.cli-command-output", "timeout=1200", "host=per-host", "kind=nextest", "resource=acacia-cli-bin", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-cli-command-output:
    env -u CARGO_BUILD_TARGET cargo nextest run --locked -p acacia-cli --no-default-features --test integration -- command_output::

# acacia bake-lighting writes probe volume data beside the scene
[private]
[group("fast"), group("host")]
[metadata("id=fast.cli-bake-lighting", "timeout=1200", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-cli-bake-lighting:
    env -u CARGO_BUILD_TARGET cargo nextest run --locked -p acacia-cli --no-default-features --features lighting --lib --bin acacia -- bake_lighting

# ECS ordinary tests
[private]
[group("fast"), group("any")]
[metadata("id=fast.ecs-tests", "timeout=900", "host=any", "kind=libtest")]
fast-ecs-tests:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-ecs --features dimension-2d --locked

# Lighting baker tests: BVH, lights, SH projection, deterministic path tracing
# and scene probe-volume bakes
[private]
[group("fast"), group("any")]
[metadata("id=fast.lightbake-tests", "timeout=900", "host=any", "kind=libtest")]
fast-lightbake-tests:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-lightbake --features scene --locked

# Value-tree codecs, serde bridge and C#-authored golden fixtures
[private]
[group("fast"), group("any")]
[metadata("id=fast.tree-tests", "timeout=900", "host=any", "kind=libtest")]
fast-tree-tests:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-tree --locked

# Rust scripting sequential executor tests
[private]
[group("fast"), group("any")]
[metadata("id=fast.script-rs-tests", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "sequential")]
fast-script-rs-tests:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-script-rs --lib --test plugin --test data_only --test integration --locked -- --include-ignored

# Rust scripting parallel executor tests
[private]
[group("fast"), group("any")]
[metadata("id=fast.script-rs-parallel-tests", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "parallel")]
fast-script-rs-parallel-tests:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-script-rs --lib --test plugin --test data_only --features acacia-ecs/parallel --locked -- --include-ignored

# Rust scripting documentation tests
[private]
[group("fast"), group("any")]
[metadata("id=fast.script-rs-doc-tests", "timeout=900", "host=any")]
fast-script-rs-doc-tests:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-script-rs --doc --locked

# Rust scripting saves and options on a real persistence store
[private]
[group("fast"), group("any")]
[metadata("id=fast.script-rs-persistence-tests", "timeout=900", "host=any", "kind=libtest")]
fast-script-rs-persistence-tests:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-script-rs --features persistence --test integration --locked -- persistence_interop::

# default-feature import format contracts
[private]
[group("fast"), group("host")]
[metadata("id=fast.import-format-contracts", "timeout=900", "host=per-host", "kind=libtest")]
fast-import-format-contracts:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-import-cli --no-default-features --locked

# import CLI model imports through the fixture worker
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.import-cli-worker-imports", "timeout=900", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
fast-import-cli-worker-imports: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-import-cli --features import-worker-fixtures --test integration --locked

# sprite atlas option rejection contract
[private]
[group("fast"), group("host")]
[metadata("id=fast.sprite-atlas-option-rejection", "timeout=900", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-sprite-atlas-option-rejection:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-import --lib sprite_atlas_importer::tests::unsupported_atlas_options_are_rejected_instead_of_ignored --locked -- --exact

# build-tool tests with the sibling import fixture worker
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.build-tests", "timeout=1200", "host=dev-only-host", "kind=libtest", "needs=node")]
fast-build-tests: import-build-libtest-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-build --locked

# editor crate unit and integration tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.editor-tests", "timeout=1200", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
fast-editor-tests: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --locked

# editor Play protocol and backend equivalence tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.editor-play-tests", "timeout=1200", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_PLAY_CHILD_PATH", justfile_directory() / "target/acacia-dev/play-child-fixture/debug/acacia-play-child")]
fast-editor-play-tests: editor-play-child-fixture
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-play --locked

# editor runtime ordinary tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.editor-runtime-tests", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_PLAY_CHILD_PATH", justfile_directory() / "target/acacia-dev/play-child-fixture/debug/acacia-play-child")]
fast-editor-runtime-tests: editor-play-child-fixture
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --locked -- --skip full::tests::present:: --skip full::tests::package_parity:: --skip full::offscreen_render::tests::render_errors::

# Play child protocol and manifest tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.play-child-tests", "timeout=1200", "host=dev-only-host", "resource=acacia-play-child-bin", "kind=libtest")]
[env("ACACIA_PLAY_CHILD_PATH", justfile_directory() / "target/acacia-dev/play-child-fixture/debug/acacia-play-child")]
fast-play-child-tests: editor-play-child-fixture
    env -u CARGO_BUILD_TARGET cargo test -p acacia-play-child --locked

# editor host managed editor tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.editor-host-tests", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu", "kind=libtest", "needs=dotnet")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
[env("ACACIA_EDITOR_DOTNET_DIR", justfile_directory() / "target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug")]
fast-editor-host-tests: import-fixture-worker editor-managed-declarations
    env -u CARGO_BUILD_TARGET -u ACACIA_ENGINE_DIR cargo test -p acacia-editor-host --features import-worker-fixtures --lib --locked -- managed_editor::

# managed source ownership regression tests
[private]
[group("fast"), group("any")]
[metadata("id=fast.managed-source-tests", "timeout=900", "host=any", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-managed-source-tests:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-engine-packages --lib managed_sources::tests:: --locked

# editor managed engine assembly sniff
[private]
[group("fast"), group("any")]
[metadata("id=fast.managed-engine-sniff", "timeout=900", "host=any", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-managed-engine-sniff:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-engine-packages --lib managed::tests:: --locked

# runtime pending-script diagnostic contract
[private]
[group("fast"), group("host")]
[metadata("id=fast.runtime-pending-script-diagnostics", "timeout=900", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-runtime-pending-script-diagnostics:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-runtime --no-default-features --features scripting-rs --lib pending_script_diagnostics::tests:: --locked

# runtime plugin dylib script contracts
[private]
[group("fast"), group("host")]
[metadata("id=fast.runtime-plugin-dylib-scripts", "timeout=900", "host=per-host", "kind=libtest")]
fast-runtime-plugin-dylib-scripts:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-runtime --no-default-features --features scripting-rs,native-plugin-dylib,acacia-physics3d --lib rust_scripts::tests:: --locked

# native plugin embedded host without C#
[private]
[group("fast"), group("host")]
[metadata("id=fast.runtime-plugin-embedded-host", "timeout=900", "host=per-host")]
fast-runtime-plugin-embedded-host:
    env -u CARGO_BUILD_TARGET cargo check -p acacia-runtime --no-default-features --features native-plugin-embedded --locked

# editor runtime in a native plugin embedded host, as the editor app links it
[private]
[group("fast"), group("host")]
[metadata("id=fast.editor-runtime-plugin-embedded-host", "timeout=900", "host=per-host")]
fast-editor-runtime-plugin-embedded-host:
    env -u CARGO_BUILD_TARGET cargo check -p acacia-editor-runtime --features acacia-runtime/native-plugin-embedded --locked

# editor application library tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.editor-app-tests", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
fast-editor-app-tests:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-app --lib --features import-worker-fixtures --locked -- --skip surfaces::tests::texture_publication::

# authored editor UI tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.editor-ui-tests", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,dotnet-output", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
[env("ACACIA_EDITOR_DOTNET_DIR", justfile_directory() / "target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug")]
[env("ACACIA_EDITOR_SOURCE_GENERATOR_PATH", justfile_directory() / "target/acacia-dev/editor-declarations/bin/Acacia.SourceGenerator/debug/Acacia.SourceGenerator.dll")]
fast-editor-ui-tests: import-fixture-worker editor-managed-declarations
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-editor-ui --lib --test integration --no-capture --locked

# authored launcher UI tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.launcher-ui-tests", "timeout=900", "host=dev-only-host", "kind=libtest")]
fast-launcher-ui-tests:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-launcher-ui --lib --test integration --locked

# MCP protocol tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.editor-mcp-tests", "timeout=900", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
fast-editor-mcp-tests: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-mcp --locked

# managed native FFI libraries
[private]
[group("fast"), group("host")]
[metadata("id=fast.managed-native-ffi", "timeout=1800", "host=per-host")]
fast-managed-native-ffi:
    .config/just/managed-native-ffi

# C# Engine tests
[private]
[group("fast"), group("host")]
[metadata("id=fast.dotnet-engine-tests", "timeout=300", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
fast-dotnet-engine-tests: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false -p:VSTestTestCaseFilter= --logger 'console;verbosity=detailed'

# C# Engine browser network contract tests
[private]
[group("fast"), group("host")]
[metadata("id=fast.dotnet-browser-network-tests", "timeout=300", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
fast-dotnet-browser-network-tests: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo --artifacts-path target/acacia-dev/managed-browser-network-contract --filter 'FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_' -p:AcaciaBrowser=true -p:AcaciaEditor=true -p:AcaciaSkipNativeBuild=true -p:SkipCargoBuildForTests=true -p:VSTestNoBuild=false '-p:VSTestTestCaseFilter=FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_' --logger 'console;verbosity=detailed'

# managed package composition contract
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.managed-package-contract", "timeout=900", "host=dev-only-host", "resource=dotnet-output", "needs=dotnet")]
fast-managed-package-contract:
    rm -f target/acacia-dev/managed-contract/report.json
    cargo run -p acacia-dev-check --locked -- packages managed

# C# Editor tests
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.dotnet-editor-tests", "timeout=900", "host=dev-only-host", "resource=dotnet-output,acacia-cli-bin", "kind=dotnet", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
fast-dotnet-editor-tests:
    dotnet test dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj --nologo -p:VSTestNoBuild=false -p:VSTestTestCaseFilter= --logger 'console;verbosity=detailed'

# pinned dotnet tool restore
[private]
[group("fast"), group("any")]
[metadata("id=fast.dotnet-tool-restore", "timeout=300", "host=any", "resource=dotnet-output", "needs=dotnet")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
fast-dotnet-tool-restore:
    dotnet tool restore

# C# Weaver tests
[private]
[group("fast"), group("any")]
[metadata("id=fast.dotnet-weaver-tests", "timeout=300", "host=any", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_ILVERIFY", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
fast-dotnet-weaver-tests: fast-dotnet-tool-restore
    dotnet test dotnet/Acacia/Weaver/Tests/WeaverTests.csproj --nologo -p:VSTestNoBuild=false -p:VSTestTestCaseFilter= --logger 'console;verbosity=detailed'

# generated FFI binding consistency
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.bindgen-consistency", "timeout=1200", "host=dev-only-host", "resource=acacia-bindgen-bin")]
fast-bindgen-consistency:
    cargo run -p acacia-bindgen --locked -- --check

# engine package catalog consistency
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.engine-package-sync", "timeout=1200", "host=dev-only-host")]
fast-engine-package-sync:
    cargo run -p acacia-dev-check --locked -- packages sync --check

# coroutine behavior runtime tests
[private]
[group("fast"), group("any")]
[metadata("id=fast.coroutines-sequential", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "sequential")]
fast-coroutines-sequential:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-script-rs --lib behavior::tests:: --locked -- --include-ignored

# coroutine behavior registration test
[private]
[group("fast"), group("any")]
[metadata("id=fast.coroutines-sequential-registration", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "sequential")]
fast-coroutines-sequential-registration:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-script-rs --test behavior_plugin --locked

# coroutine behavior runtime tests
[private]
[group("fast"), group("any")]
[metadata("id=fast.coroutines-parallel", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "parallel")]
fast-coroutines-parallel:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-script-rs --features acacia-ecs/parallel --lib behavior::tests:: --locked -- --include-ignored

# coroutine behavior registration test
[private]
[group("fast"), group("any")]
[metadata("id=fast.coroutines-parallel-registration", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "parallel")]
fast-coroutines-parallel-registration:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-script-rs --features acacia-ecs/parallel --test behavior_plugin --locked

# window backend library tests
[private]
[group("fast"), group("host")]
[metadata("id=fast.window-library", "timeout=600", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-window-library:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-winit --lib --locked

# window backend documentation tests
[private]
[group("fast"), group("host")]
[metadata("id=fast.window-docs", "timeout=600", "host=per-host")]
fast-window-docs:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-winit --doc --locked

# project test native SDK
[private]
[group("fast"), group("test-framework"), group("any")]
[metadata("id=fast.test-framework-native-sdk", "timeout=1200", "host=any", "kind=libtest")]
fast-test-framework-native-sdk:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test --lib --features native

# project test static registration macros
[private]
[group("fast"), group("test-framework"), group("any")]
[metadata("id=fast.test-framework-derive", "timeout=1200", "host=any", "kind=libtest")]
fast-test-framework-derive:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-derive --lib

# project test application host and evidence
[private]
[group("fast"), group("test-framework"), group("host")]
[metadata("id=fast.test-framework-host", "timeout=1200", "host=per-host", "kind=libtest")]
fast-test-framework-host:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-host --lib --features player,input

# project test process supervision contracts
[private]
[group("fast"), group("test-framework"), group("host")]
[metadata("id=fast.test-framework-process", "timeout=1200", "host=per-host", "kind=libtest")]
fast-test-framework-process:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-process-supervisor --lib

# project test framework documentation tests
[private]
[group("fast"), group("test-framework"), group("any")]
[metadata("id=fast.test-framework-native-sdk-docs", "timeout=1200", "host=any")]
fast-test-framework-native-sdk-docs:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test --no-default-features --doc --features native

# project test framework documentation tests
[private]
[group("fast"), group("test-framework"), group("any")]
[metadata("id=fast.test-framework-derive-docs", "timeout=1200", "host=any")]
fast-test-framework-derive-docs:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-derive --no-default-features --doc

# project test framework documentation tests
[private]
[group("fast"), group("test-framework"), group("host")]
[metadata("id=fast.test-framework-host-docs", "timeout=1200", "host=per-host")]
fast-test-framework-host-docs:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-host --no-default-features --doc --features player,input

# project test framework documentation tests
[private]
[group("fast"), group("test-framework"), group("host")]
[metadata("id=fast.test-framework-runner-docs", "timeout=1200", "host=per-host")]
fast-test-framework-runner-docs:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --no-default-features --doc

# project test worker transport, selection, and report contracts
[private]
[group("fast"), group("test-framework"), group("host")]
[metadata("id=fast.test-framework-runner", "timeout=900", "host=per-host", "kind=nextest", "needs=cargo-nextest,node")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-test-framework-runner:
    env -u CARGO_BUILD_TARGET cargo nextest run --locked -p acacia-test-runner --no-default-features --lib

# project test CLI selection, progress, and reports
[private]
[group("fast"), group("test-framework"), group("dev-only-host")]
[metadata("id=fast.test-framework-cli", "timeout=1200", "host=dev-only-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-test-framework-cli:
    env -u CARGO_BUILD_TARGET cargo nextest run --locked -p acacia-cli --no-default-features --features test --lib --bin acacia

# project test CLI process cancellation and typed failure responses
[private]
[group("fast"), group("test-framework"), group("dev-only-host")]
[metadata("id=fast.test-framework-cli-process", "timeout=1200", "host=dev-only-host", "kind=nextest", "resource=acacia-cli-bin", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-test-framework-cli-process:
    env -u CARGO_BUILD_TARGET cargo nextest run --locked -p acacia-cli --no-default-features --features test --test integration -- project_test_process::

# project test App session lifecycle and input delivery
[private]
[group("fast"), group("test-framework"), group("dev-only-host")]
[metadata("id=fast.test-framework-sessions", "timeout=1800", "host=dev-only-host", "kind=libtest")]
fast-test-framework-sessions:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-runtime --features project-tests,import-worker-fixtures --lib full::testing::tests::session_tests

# project test semantic UI routing without a device
[private]
[group("fast"), group("test-framework"), group("dev-only-host")]
[metadata("id=fast.test-framework-ui", "timeout=1800", "host=dev-only-host", "kind=libtest")]
fast-test-framework-ui:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-runtime --features project-tests,import-worker-fixtures --lib full::testing::tests::ui_tests

# project test independent frame and fixed clocks
[private]
[group("fast"), group("test-framework"), group("dev-only-host")]
[metadata("id=fast.test-framework-clocks", "timeout=1800", "host=dev-only-host", "kind=libtest")]
fast-test-framework-clocks:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-runtime --features project-tests,import-worker-fixtures --lib full::tests::clock

# C# project testing SDK, static registration, and engine awaiters
[private]
[group("fast"), group("test-framework"), group("any")]
[metadata("id=fast.dotnet-testing-tests", "timeout=300", "host=any", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
fast-dotnet-testing-tests:
    dotnet test dotnet/Acacia/Testing/Tests/Acacia.Testing.Tests.csproj --nologo --artifacts-path target/acacia-dev/managed-testing -p:AcaciaEditor=true -p:VSTestNoBuild=false -p:VSTestTestCaseFilter= --logger 'console;verbosity=detailed'

# Test the Rust editor scripting API with every feature.
[private]
[group("fast"), group("dev-only-host")]
[metadata("id=fast.editor-rs-tests", "timeout=900", "host=dev-only-host", "kind=libtest")]
fast-editor-rs-tests:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-rs --all-features
