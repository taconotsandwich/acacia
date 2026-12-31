# rustfmt check
[private, group("fast")]
[metadata("id=fast.rustfmt", "timeout=240", "host=any-dev-only-host")]
fast-rustfmt:
    just lint fmt

# source line and column caps check
[private, group("fast")]
[metadata("id=fast.source-caps", "timeout=900", "host=any-dev-only-host")]
fast-source-caps:
    just lint caps

# unsafe keyword budget check
[private, group("fast")]
[metadata("id=fast.unsafe-budget", "timeout=900", "host=any")]
fast-unsafe-budget:
    just lint unsafe

# taffy calc feature ban while LayoutTree is Send
[private, group("fast")]
[metadata("id=fast.taffy-calc-off", "timeout=300", "host=any")]
fast-taffy-calc-off:
    just lint taffy

# source cyclomatic complexity check
[private, group("fast")]
[metadata("id=fast.complexity", "timeout=900", "host=dev-only-host")]
fast-complexity:
    cargo run -p acacia-dev-check --locked -- check complexity

# wgpu external texture ban
[private, group("fast")]
[metadata("id=fast.external-texture", "timeout=900", "host=dev-only-host")]
fast-external-texture:
    cargo run -p acacia-dev-check --locked -- external-texture

# game CLI baseline clippy
[private, group("fast")]
[metadata("id=fast.game-cli-clippy", "timeout=1200", "host=dev-only-host")]
fast-game-cli-clippy:
    just lint cli --quick

# dev tooling baseline clippy
[private, group("fast")]
[metadata("id=fast.dev-cli-clippy", "timeout=1200", "host=dev-only-host")]
fast-dev-cli-clippy:
    just lint dev --quick

# editor baseline clippy
[private, group("fast")]
[metadata("id=fast.editor-clippy", "timeout=1200", "host=dev-only-host")]
fast-editor-clippy:
    just lint editor --quick

# capability probe and UI session unit tests
[private, group("fast")]
[metadata("id=fast.dev-tests", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests:
    cargo test -p acacia-dev-probe --locked

# benchmark runner unit tests
[private, group("fast")]
[metadata("id=fast.dev-tests-bench", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-bench:
    cargo test -p acacia-bench --locked --no-fail-fast

# step catalog and bin lane guard unit tests
[private, group("fast")]
[metadata("id=fast.dev-tests-catalog", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-catalog:
    cargo test -p acacia-dev-catalog --locked --no-fail-fast

# gate and package check unit tests
[private, group("fast")]
[metadata("id=fast.dev-tests-check", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-check:
    cargo test -p acacia-dev-check --locked --no-fail-fast

# API site generator unit tests
[private, group("fast")]
[metadata("id=fast.dev-tests-docs", "timeout=3600", "host=any-dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-docs:
    cargo test -p acacia-dev-docs --locked

# fixture staging unit tests
[private, group("fast")]
[metadata("id=fast.dev-tests-fixtures", "timeout=3600", "host=dev-only-host", "kind=libtest", "packages=acacia-rendering")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-fixtures:
    cargo test -p acacia-dev-fixtures --features benchmarks --locked --no-fail-fast

# formal catalog and proof runner unit tests
[private, group("fast")]
[metadata("id=fast.dev-tests-formal", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-formal:
    cargo test -p acacia-dev-formal --locked --no-fail-fast

# sample inspection unit tests
[private, group("fast")]
[metadata("id=fast.dev-tests-inspect", "timeout=3600", "host=dev-only-host", "resource=acacia-dev-test-bin", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-inspect:
    cargo test -p acacia-dev-inspect --no-default-features --locked --no-fail-fast

# LTC table generator unit tests
[private, group("fast")]
[metadata("id=fast.dev-tests-ltc-table", "timeout=3600", "host=any-dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-ltc-table:
    cargo test -p acacia-ltc-table --locked

# workspace policy tests
[private, group("fast")]
[metadata("id=fast.dev-tests-policy", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-policy:
    cargo test -p acacia-dev-policy --locked --no-fail-fast

# dev tool support unit tests
[private, group("fast")]
[metadata("id=fast.dev-tests-support", "timeout=3600", "host=dev-only-host", "kind=libtest")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/dev-tests")]
fast-dev-tests-support:
    cargo test -p acacia-dev-support --locked --no-fail-fast

# native Windows jobserver and argument boundary
[private, metadata("id=fast.windows-jobserver", "timeout=600", "host=windows", "kind=libtest")]
fast-windows-jobserver:
    cargo test -p acacia-dev-policy --test integration host_profile::native_jobserver_preserves_arguments_and_shares_its_pool --locked -- --exact

# CLI help, version, and failure output contracts
[private, group("fast")]
[metadata("id=fast.cli-command-output", "timeout=1200", "host=dev-only-host", "kind=nextest", "resource=acacia-cli-bin", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-cli-command-output:
    cargo nextest run --no-fail-fast --locked -p acacia-cli --no-default-features --test integration -- command_output::

# acacia build lighting writes probe volume data beside the scene
[private, group("fast")]
[metadata("id=fast.cli-bake-lighting", "timeout=1200", "host=dev-only-host", "kind=nextest", "needs=cargo-nextest", "packages=acacia-rendering3d")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-cli-bake-lighting:
    cargo nextest run --no-fail-fast --locked -p acacia-cli --no-default-features --features lighting,acacia-rendering3d --lib --bin acacia -- bake_lighting

# CLI glTF import publication and rejected-input outside-in tests
[private, group("fast")]
[metadata("id=fast.cli-import-workflows", "timeout=1200", "host=dev-only-host", "kind=libtest", "resource=acacia-cli-bin", "packages=acacia-import-gltf")]
[metadata("fixtures=import-worker")]
fast-cli-import-workflows: import-fixture-worker
    cargo test --no-fail-fast --locked -p acacia-cli --no-default-features --features import,acacia-import-gltf --test integration -- import_workflows:: --ignored --nocapture

# CLI persistence save, load, corrupt and unsupported-schema rollback outside-in tests
[private, group("fast")]
[metadata("id=fast.cli-persistence", "timeout=1200", "host=dev-only-host", "kind=libtest", "resource=acacia-cli-bin", "packages=acacia-persistence")]
[metadata("fixtures=import-worker")]
fast-cli-persistence: import-fixture-worker
    cargo test --no-fail-fast --locked -p acacia-cli --no-default-features --features build,acacia-persistence,scripting-rs --test integration -- persistence:: --ignored --nocapture

# CLI Rust-only managed-SDK absence-boundary test
[private, group("fast")]
[metadata("id=fast.cli-managed-sdk", "timeout=1200", "host=dev-only-host", "kind=libtest", "resource=acacia-cli-bin")]
[metadata("fixtures=import-worker")]
fast-cli-managed-sdk: import-fixture-worker
    cargo test --no-fail-fast --locked -p acacia-cli --no-default-features --features build,scripting-rs --test integration -- managed_sdk:: --ignored --nocapture

# acacia-core unit tests without std
[private, group("fast")]
[metadata("id=fast.acacia-core.no-std-lib", "timeout=300", "host=any", "kind=libtest")]
fast-acacia-core-no-std-lib:
    cargo test --locked -p acacia-core --no-default-features --lib

# ECS ordinary tests
[private, group("fast")]
[metadata("id=fast.ecs-tests", "timeout=900", "host=any", "kind=libtest")]
fast-ecs-tests:
    cargo test -p acacia-ecs --features dimension-2d --locked --no-fail-fast

# Lighting baker tests: BVH, lights, SH projection, deterministic path tracing
# and scene probe-volume bakes
[private, group("fast")]
[metadata("id=fast.lightbake-tests", "timeout=900", "host=any", "kind=libtest", "packages=acacia-rendering3d")]
fast-lightbake-tests:
    cargo test -p acacia-lightbake --features scene --locked --no-fail-fast

# Value-tree codecs, serde bridge and C#-authored golden fixtures
[private, group("fast")]
[metadata("id=fast.tree-tests", "timeout=900", "host=any", "kind=libtest")]
fast-tree-tests:
    cargo test -p acacia-tree --locked --no-fail-fast

# Script runtime sequential executor tests
[private, group("fast")]
[metadata("id=fast.script-host-tests", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "sequential")]
fast-script-host-tests:
    cargo test -p acacia-script-host --lib --locked --no-fail-fast -- --include-ignored

# Rust scripting sequential executor tests
[private, group("fast")]
[metadata("id=fast.script-rs-tests", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "sequential")]
fast-script-rs-tests:
    cargo test -p acacia-script-rs --lib --test plugin --test data_only --test integration --locked --no-fail-fast -- --include-ignored

# Script runtime parallel executor tests
[private, group("fast")]
[metadata("id=fast.script-host-parallel-tests", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "parallel")]
fast-script-host-parallel-tests:
    cargo test -p acacia-script-host --lib --features acacia-ecs/parallel,profiler --locked --no-fail-fast -- --include-ignored

# Rust scripting parallel executor tests
[private, group("fast")]
[metadata("id=fast.script-rs-parallel-tests", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "parallel")]
fast-script-rs-parallel-tests:
    cargo test -p acacia-script-rs --lib --test plugin --test data_only --features acacia-ecs/parallel,profiler --locked --no-fail-fast -- --include-ignored

# Rust scripting documentation tests
[private, group("fast")]
[metadata("id=fast.script-rs-doc-tests", "timeout=900", "host=any")]
fast-script-rs-doc-tests:
    cargo test -p acacia-script-rs --doc --locked

# Rust scripting saves and options on a real persistence store
[private, group("fast")]
[metadata("id=fast.runtime-persistence-tests", "timeout=900", "host=per-host", "resource=acacia-runtime-bin", "kind=libtest", "packages=acacia-persistence")]
fast-runtime-persistence-tests:
    cargo test -p acacia-runtime --no-default-features --features acacia-persistence,scripting-rs --test integration --locked -- persistence_interop::

# Rust script attach with the node component registry
[private, group("fast")]
[metadata("id=fast.script-rs-node-components-tests", "timeout=900", "host=any", "kind=libtest")]
fast-script-rs-node-components-tests:
    cargo test -p acacia-script-host --features node-components --lib --locked -- attach::tests::requirements::

# default-feature import format contracts
[private, group("fast")]
[metadata("id=fast.import-format-contracts", "timeout=900", "host=dev-only-host", "kind=libtest", "packages=every")]
fast-import-format-contracts:
    cargo test -p acacia-import-cli --no-default-features --features acacia-import-fbx,acacia-import-gltf,acacia-import-obj --locked --no-fail-fast

# import CLI model imports through the fixture worker
[private, group("fast")]
[metadata("id=fast.import-cli-worker-imports", "timeout=900", "host=dev-only-host", "kind=libtest", "packages=every")]
[metadata("fixtures=import-worker")]
fast-import-cli-worker-imports: import-fixture-worker
    cargo test -p acacia-import-cli --features import-worker-fixtures --test integration --locked

# sprite atlas option rejection contract
[private, group("fast")]
[metadata("id=fast.sprite-atlas-option-rejection", "timeout=900", "host=any-dev-only-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-sprite-atlas-option-rejection:
    cargo nextest run --no-fail-fast -p acacia-rendering2d-import --lib sprite_atlas_importer::tests::unsupported_atlas_options_are_rejected_instead_of_ignored --locked -- --exact

# build-tool tests with the sibling import fixture worker
[private, group("fast")]
[metadata("id=fast.build-tests", "timeout=1200", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=node", "packages=every")]
fast-build-tests: import-build-libtest-worker
    cargo test -p acacia-build --locked --no-fail-fast

# editor crate unit and integration tests
[private, group("fast")]
[metadata("id=fast.editor-tests", "timeout=1200", "host=dev-only-host", "kind=libtest")]
[metadata("fixtures=import-worker")]
fast-editor-tests: import-fixture-worker
    cargo test -p acacia-editor --features import-worker-fixtures,test-support --locked --no-fail-fast

# editor Play protocol and backend equivalence tests
[private, group("fast")]
[metadata("id=fast.editor-play-tests", "timeout=1200", "host=dev-only-host", "kind=libtest")]
[metadata("fixtures=play-child")]
fast-editor-play-tests: editor-play-child-fixture
    cargo test -p acacia-editor-play --locked --no-fail-fast

# editor runtime ordinary tests
[private, group("fast")]
[metadata("id=fast.editor-runtime-tests", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=play-child")]
fast-editor-runtime-tests: editor-play-child-fixture
    cargo test -p acacia-editor-runtime --features presentation,test-support --locked --no-fail-fast

# editor runtime tests as the image of a dedicated server links it
[private, group("fast")]
[metadata("id=fast.editor-runtime-server-tests", "timeout=1200", "host=dev-only-host", "kind=libtest")]
fast-editor-runtime-server-tests:
    cargo test -p acacia-editor-runtime --features test-support --locked --no-fail-fast

# Play child protocol and manifest tests
[private, group("fast")]
[metadata("id=fast.play-child-tests", "timeout=1200", "host=dev-only-host", "resource=acacia-play-child-bin", "kind=libtest")]
[metadata("fixtures=play-child")]
fast-play-child-tests: editor-play-child-fixture
    cargo test -p acacia-play-child --no-default-features --features play-backend,gamepad,input-maps,node-references,presentation --locked --no-fail-fast

# Play child tests as the image of a dedicated server links it
[private, group("fast")]
[metadata("id=fast.play-child-server-tests", "timeout=1200", "host=dev-only-host", "resource=acacia-play-child-bin", "kind=libtest")]
[metadata("fixtures=play-child")]
fast-play-child-server-tests: editor-play-child-fixture
    cargo test -p acacia-play-child --no-default-features --features play-backend,gamepad,input-maps,node-references --locked --no-fail-fast

# editor host contract and contribution tests
[private, group("fast")]
[metadata("id=fast.editor-host-tests", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu", "kind=libtest", "needs=dotnet")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker,play-child,editor-dotnet")]
fast-editor-host-tests: import-fixture-worker editor-play-child-fixture editor-managed-declarations
    env -u ACACIA_ENGINE_DIR cargo test -p acacia-editor-host --features import-worker-fixtures,test-support --lib --locked

# managed source ownership regression tests
[private, group("fast")]
[metadata("id=fast.managed-source-tests", "timeout=900", "host=any-dev-only-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-managed-source-tests:
    cargo nextest run --no-fail-fast -p acacia-engine-packages --lib managed_sources::tests:: --locked

# editor managed engine assembly sniff
[private, group("fast")]
[metadata("id=fast.managed-engine-sniff", "timeout=900", "host=any-dev-only-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-managed-engine-sniff:
    cargo nextest run --no-fail-fast -p acacia-engine-packages --lib managed::tests:: --locked

# runtime pending-script diagnostic contract
[private, group("fast")]
[metadata("id=fast.runtime-pending-script-diagnostics", "timeout=900", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-runtime-pending-script-diagnostics:
    cargo nextest run --no-fail-fast -p acacia-runtime --no-default-features --features scripting-rs --lib pending_script_diagnostics::tests:: --locked

# runtime plugin dylib script contracts
[private, group("fast")]
[metadata("id=fast.runtime-plugin-dylib-scripts", "timeout=900", "host=per-host", "kind=libtest", "packages=acacia-physics3d")]
fast-runtime-plugin-dylib-scripts:
    cargo test -p acacia-runtime --no-default-features --features scripting-rs,native-plugin-dylib,acacia-physics3d --lib rust_scripts::tests:: --locked

# native plugin embedded host without C#
[private, group("fast")]
[metadata("id=fast.runtime-plugin-embedded-host", "timeout=900", "host=per-host")]
fast-runtime-plugin-embedded-host:
    cargo check -p acacia-runtime --no-default-features --features native-plugin-embedded --locked

# editor runtime in a native plugin embedded host, as the editor app links it
[private, group("fast")]
[metadata("id=fast.editor-runtime-plugin-embedded-host", "timeout=900", "host=dev-only-host")]
fast-editor-runtime-plugin-embedded-host:
    cargo check -p acacia-editor-runtime --features presentation,acacia-runtime/native-plugin-embedded --locked

# Acacia facade crate isolation and surface tests
[private, group("fast")]
[metadata("id=fast.rust-facade", "timeout=1800", "host=dev-only-host", "kind=libtest", "packages=every")]
fast-rust-facade:
    cargo test --no-fail-fast --locked -p acacia --no-default-features --test integration -- rust_facade:: --ignored --nocapture

# editor application library tests
[private, group("fast")]
[metadata("id=fast.editor-app-tests", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
fast-editor-app-tests: import-fixture-worker
    cargo test -p acacia-editor-app --no-default-features --lib --features editor-package-acacia-editor,import-worker-fixtures --locked -- --skip surfaces::tests::texture_publication::

# authored editor UI tests
[private, group("fast")]
[metadata("id=fast.editor-ui-tests", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,dotnet-output", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_EDITOR_SOURCE_GENERATOR_PATH", justfile_directory() / "target/acacia-dev/editor-declarations/bin/Acacia.SourceGenerator/debug/Acacia.SourceGenerator.dll")]
[metadata("fixtures=import-worker,editor-dotnet")]
fast-editor-ui-tests: import-fixture-worker editor-managed-declarations
    cargo nextest run --no-fail-fast -p acacia-editor-ui --lib --locked

# authored editor UI driven through the composed editor
[private, group("fast")]
[metadata("id=fast.editor-app-ui-tests", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,dotnet-output", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_EDITOR_SOURCE_GENERATOR_PATH", justfile_directory() / "target/acacia-dev/editor-declarations/bin/Acacia.SourceGenerator/debug/Acacia.SourceGenerator.dll")]
[metadata("fixtures=import-worker,editor-dotnet")]
fast-editor-app-ui-tests: import-fixture-worker editor-managed-declarations
    cargo nextest run --no-fail-fast -p acacia-editor-app --no-default-features --features editor-package-acacia-editor,import-worker-fixtures --test editor_ui --locked

# graph editor panel tests mounted in the editor shell
[private, group("fast")]
[metadata("id=fast.graph-editor-tests", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,dotnet-output", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_EDITOR_SOURCE_GENERATOR_PATH", justfile_directory() / "target/acacia-dev/editor-declarations/bin/Acacia.SourceGenerator/debug/Acacia.SourceGenerator.dll")]
[metadata("fixtures=import-worker,editor-dotnet")]
fast-graph-editor-tests: import-fixture-worker editor-managed-declarations
    cargo nextest run --no-fail-fast -p acacia-graph-editor --features host,shell --test integration --locked

# authored launcher UI tests
[private, group("fast")]
[metadata("id=fast.launcher-ui-tests", "timeout=900", "host=dev-only-host", "kind=libtest", "packages=acacia-editor")]
fast-launcher-ui-tests:
    cargo test -p acacia-launcher-ui --lib --test integration --locked --no-fail-fast

# MCP protocol tests
[private, group("fast")]
[metadata("id=fast.editor-mcp-tests", "timeout=900", "host=dev-only-host", "kind=libtest")]
[metadata("fixtures=import-worker")]
fast-editor-mcp-tests: import-fixture-worker
    cargo test -p acacia-editor-mcp --locked --no-fail-fast

# managed native FFI libraries
[private, group("fast")]
[metadata("id=fast.managed-native-ffi", "timeout=1800", "host=per-host", "resource=acacia-dev-packages-bin")]
fast-managed-native-ffi:
    .config/just/managed-native-ffi

# C# Engine tests
[private, group("fast")]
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
[private, group("fast")]
[metadata("id=fast.dotnet-browser-network-tests", "timeout=300", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
fast-dotnet-browser-network-tests: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo --artifacts-path target/acacia-dev/managed-browser-network-contract --filter 'FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_' -p:AcaciaBrowser=true -p:AcaciaEditor=true -p:VSTestNoBuild=false '-p:VSTestTestCaseFilter=FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_' --logger 'console;verbosity=detailed'

# managed package composition contract
[private, group("fast")]
[metadata("id=fast.managed-package-contract", "timeout=900", "host=any-dev-only-host", "resource=dotnet-output,acacia-dev-packages-bin", "needs=dotnet")]
fast-managed-package-contract:
    rm -f target/acacia-dev/managed-contract/report.json
    cargo run -p acacia-dev-packages --locked -- managed

# managed editor native FFI library
[private, group("fast")]
[metadata("id=fast.managed-editor-ffi", "timeout=1800", "host=dev-only-host")]
fast-managed-editor-ffi:
    .config/just/managed-editor-ffi

# C# Editor tests
[private, group("fast")]
[metadata("id=fast.dotnet-editor-tests", "timeout=900", "host=dev-only-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaEditorNativeTargetDir", justfile_directory() / "target/acacia-dev/managed-editor-ffi")]
[env("AcaciaImportWorkerDir", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug")]
fast-dotnet-editor-tests: fast-managed-editor-ffi import-fixture-worker
    dotnet test dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj --nologo -p:VSTestNoBuild=false -p:VSTestTestCaseFilter= --logger 'console;verbosity=detailed'

# pinned dotnet tool restore
[private, group("fast")]
[metadata("id=fast.dotnet-tool-restore", "timeout=300", "host=any", "resource=dotnet-output", "needs=dotnet")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
fast-dotnet-tool-restore:
    dotnet tool restore

# C# Weaver tests
[private, group("fast")]
[metadata("id=fast.dotnet-weaver-tests", "timeout=300", "host=any-dev-only-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_ILVERIFY", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
fast-dotnet-weaver-tests: fast-dotnet-tool-restore
    dotnet test dotnet/Acacia/Weaver/Tests/WeaverTests.csproj --nologo -p:VSTestNoBuild=false -p:VSTestTestCaseFilter= --logger 'console;verbosity=detailed'

# generated FFI binding consistency
[private, group("fast")]
[metadata("id=fast.bindgen-consistency", "timeout=1200", "host=dev-only-host", "resource=acacia-bindgen-bin", "packages=acacia-ui")]
fast-bindgen-consistency:
    cargo run -p acacia-bindgen --features ui --locked -- --check

# UI layout check against the Web Platform Tests and fixtures
[private, group("fast")]
[metadata("id=fast.ui-layout-check", "timeout=1200", "host=any-dev-only-host", "kind=libtest", "packages=acacia-ui")]
fast-ui-layout-check:
    cargo test -p acacia-ui-mount --lib layout_check --locked

# C# analyzer tests
[private, group("fast")]
[metadata("id=fast.dotnet-analyzer-tests", "timeout=300", "host=any-dev-only-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
fast-dotnet-analyzer-tests:
    dotnet test dotnet/Acacia/Analyzers/Tests/Acacia.Analyzers.Tests.csproj --nologo -p:VSTestNoBuild=false -p:VSTestTestCaseFilter= --logger 'console;verbosity=detailed'

# C# Engine benchmarks build
[private, group("fast")]
[metadata("id=fast.dotnet-engine-benchmarks-build", "timeout=600", "host=any-dev-only-host", "resource=dotnet-output", "needs=dotnet", "packages=acacia-networking,acacia-ui")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
fast-dotnet-engine-benchmarks-build:
    dotnet build dotnet/Acacia/Engine/Benchmarks/Acacia.Engine.Benchmarks.csproj --nologo -p:AcaciaEditor=true

# C# Engine build at the engine profile
[private, group("fast")]
[metadata("id=fast.dotnet-engine-build", "timeout=600", "host=any-dev-only-host", "resource=dotnet-output", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
fast-dotnet-engine-build:
    dotnet build dotnet/Acacia/Engine/Acacia.Engine.csproj --nologo -p:AcaciaEditor=true

# the engine package contract, and the engine packages each step turns on
[private, group("fast")]
[metadata("id=fast.engine-package-sync", "timeout=1200", "host=any-dev-only-host", "resource=acacia-dev-packages-bin")]
fast-engine-package-sync:
    cargo run -p acacia-dev-packages --locked
    cargo run -p acacia-dev-catalog --locked -- package-steps

# coroutine behavior runtime tests
[private, group("fast")]
[metadata("id=fast.coroutines-sequential", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "sequential")]
fast-coroutines-sequential:
    cargo test -p acacia-script-host --lib behavior::tests:: --locked -- --include-ignored

# coroutine behavior registration test
[private, group("fast")]
[metadata("id=fast.coroutines-sequential-registration", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "sequential")]
fast-coroutines-sequential-registration:
    cargo test -p acacia-script-rs --test behavior_plugin --locked

# coroutine behavior runtime tests
[private, group("fast")]
[metadata("id=fast.coroutines-parallel", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "parallel")]
fast-coroutines-parallel:
    cargo test -p acacia-script-host --features acacia-ecs/parallel --lib behavior::tests:: --locked -- --include-ignored

# coroutine behavior registration test
[private, group("fast")]
[metadata("id=fast.coroutines-parallel-registration", "timeout=900", "host=any", "kind=libtest")]
[env("ACACIA_TEST_SCRIPT_EXECUTOR", "parallel")]
fast-coroutines-parallel-registration:
    cargo test -p acacia-script-rs --features acacia-ecs/parallel --test behavior_plugin --locked

# window backend library tests
[private, group("fast")]
[metadata("id=fast.window-library", "timeout=600", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-window-library:
    cargo nextest run --no-fail-fast -p acacia-winit --lib --locked

# window backend documentation tests
[private, group("fast")]
[metadata("id=fast.window-docs", "timeout=600", "host=per-host")]
fast-window-docs:
    cargo test -p acacia-winit --doc --locked

# project test native SDK
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-native-sdk", "timeout=1200", "host=per-host", "kind=libtest")]
fast-test-framework-native-sdk:
    cargo test --locked -p acacia-test --lib --features native

# project test static registration macros
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-derive", "timeout=1200", "host=any", "kind=libtest")]
fast-test-framework-derive:
    cargo test --locked -p acacia-test-derive --lib

# project test application host and evidence
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-host", "timeout=1200", "host=per-host", "kind=libtest")]
fast-test-framework-host:
    cargo test --locked -p acacia-test-host --lib --features player,input,ui

# project test process supervision contracts
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-process", "timeout=1200", "host=per-host", "kind=libtest")]
fast-test-framework-process:
    cargo test --locked -p acacia-process-supervisor --lib

# project test framework documentation tests
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-native-sdk-docs", "timeout=1200", "host=per-host")]
fast-test-framework-native-sdk-docs:
    cargo test --locked -p acacia-test --no-default-features --doc --features native

# project test framework documentation tests
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-derive-docs", "timeout=1200", "host=any")]
fast-test-framework-derive-docs:
    cargo test --locked -p acacia-test-derive --no-default-features --doc

# project test framework documentation tests
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-host-docs", "timeout=1200", "host=per-host")]
fast-test-framework-host-docs:
    cargo test --locked -p acacia-test-host --no-default-features --doc --features player,input

# project test framework documentation tests
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-runner-docs", "timeout=1200", "host=dev-only-host")]
fast-test-framework-runner-docs:
    cargo test --locked -p acacia-test-runner --no-default-features --doc

# project test worker transport, selection, and report contracts
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-runner", "timeout=1800", "host=dev-only-host", "kind=nextest", "needs=cargo-nextest,node")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-test-framework-runner:
    cargo nextest run --no-fail-fast --locked -p acacia-test-runner --no-default-features --features build --lib

# project test CLI selection, progress, and reports
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-cli", "timeout=1200", "host=dev-only-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
fast-test-framework-cli:
    cargo nextest run --no-fail-fast --locked -p acacia-cli --no-default-features --features test --lib --bin acacia

# project test CLI process cancellation and typed failure responses
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-cli-process", "timeout=1200", "host=dev-only-host", "kind=nextest", "resource=acacia-cli-bin", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
[metadata("fixtures=import-worker")]
fast-test-framework-cli-process: import-fixture-worker
    cargo nextest run --no-fail-fast --locked -p acacia-cli --no-default-features --features test,scripting-rs --test integration -- project_test_process::

# project test App session lifecycle and input delivery
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-sessions", "timeout=1800", "host=dev-only-host", "kind=libtest")]
fast-test-framework-sessions:
    cargo test --locked -p acacia-editor-runtime --features project-tests,import-worker-fixtures --lib testing::tests::session_tests

# project test semantic UI routing without a device
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-ui", "timeout=1800", "host=any-dev-only-host", "kind=libtest")]
fast-test-framework-ui:
    cargo test --locked -p acacia-input-editor --features project-tests,acacia-editor-runtime/import-worker-fixtures --lib play::tests::project_tests

# project test independent frame and fixed clocks
[private, group("fast"), group("test-framework")]
[metadata("id=fast.test-framework-clocks", "timeout=1800", "host=dev-only-host", "kind=libtest")]
fast-test-framework-clocks:
    cargo test --locked -p acacia-editor-runtime --features project-tests,import-worker-fixtures --lib tests::clock

# C# project testing SDK, static registration, and engine awaiters
[private, group("fast"), group("test-framework")]
[metadata("id=fast.dotnet-testing-tests", "timeout=300", "host=any", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
fast-dotnet-testing-tests:
    dotnet test dotnet/Acacia/Testing/Tests/Acacia.Testing.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false -p:VSTestTestCaseFilter= --logger 'console;verbosity=detailed'

# water pass placement in the render pipeline, without a device
[private, group("fast")]
[metadata("id=fast.water-draw", "timeout=300", "host=dev-only-host", "kind=libtest", "packages=acacia-water")]
fast-water-draw:
    cargo test --locked -p acacia-water --features runtime-render --lib gpu::draw::tests::

# render feature order of the runtime's players, without a device
[private, group("fast")]
[metadata("id=fast.runtime-render-order", "timeout=450", "host=dev-only-host", "kind=libtest", "packages=every")]
fast-runtime-render-order:
    cargo test --locked -p acacia-runtime --lib --no-default-features --features test-support,acacia-rendering2d,acacia-rendering3d,acacia-post,acacia-ui,acacia-particles2d,acacia-particles3d,acacia-terrain3d,acacia-lighting2d,acacia-water,acacia-environment3d tests::render_order::
