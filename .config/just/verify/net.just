# network protocol and replication units
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.protocol-unit", "timeout=600", "host=per-host", "kind=libtest")]
net-protocol-unit:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --lib --features ffi-quic,insecure-skip-verify,dimension-2d -- --test-threads=1

# Rust scripting storage and generated replication bindings
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.native-script-sdk", "timeout=600", "host=any", "kind=libtest")]
net-native-script-sdk:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-script-rs --lib -- --test-threads=1

# Rust callback reservations and rollback
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.script-commands-native", "timeout=600", "host=any", "kind=libtest")]
net-script-commands-native:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-core --no-default-features --features std --lib script_commands:: -- --test-threads=1

# managed callback reservations and rollback
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.script-commands-managed", "timeout=600", "host=any", "kind=libtest")]
net-script-commands-managed:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-core --features managed,dimension-2d,dimension-3d --lib script_commands:: -- --test-threads=1

# release-mode managed script insertion and retirement
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.managed-storage-release", "timeout=600", "host=any", "kind=libtest")]
net-managed-storage-release:
    env -u CARGO_BUILD_TARGET cargo test --locked --release -p acacia-scripting-core --features managed,dimension-2d,dimension-3d --lib managed_script_store:: -- --test-threads=1

# shared fixed simulation time for both scripting hosts
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.script-clock", "timeout=600", "host=any", "kind=libtest")]
net-script-clock:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-core --lib --features host-time,managed,dimension-2d,dimension-3d time:: -- --test-threads=1

# mixed script lifecycle simulation clock
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.script-clock-dispatch", "timeout=600", "host=per-host", "kind=libtest")]
net-script-clock-dispatch:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-ffi --lib --features dimension-2d,dimension-3d,acacia-ecs/parallel lifecycle_graph -- --test-threads=1

# Rust-only deferred node asset spawning
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.node-commands-native", "timeout=600", "host=any", "kind=libtest")]
net-node-commands-native:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-node --no-default-features --features script-spawn,dimension-2d,dimension-3d --test integration script_spawn:: -- --test-threads=1

# managed deferred node asset spawning
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.node-commands-managed", "timeout=600", "host=any", "kind=libtest")]
net-node-commands-managed:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-node --features script-spawn --test integration script_spawn:: -- --test-threads=1

# native script asset operations and deferred spawning
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.native-asset-api", "timeout=600", "host=any", "kind=libtest")]
net-native-asset-api:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-script-rs --features assets,dimension-2d,dimension-3d --lib assets -- --test-threads=1

# node asset identities, hierarchy, and rollback
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.node-spawn", "timeout=600", "host=any", "kind=libtest")]
net-node-spawn:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-node --lib load::tests:: -- --test-threads=1

# Rust-only node asset script references
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.native-node-spawn", "timeout=600", "host=any", "kind=libtest")]
net-native-node-spawn:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-node --no-default-features --features std,scripting,dimension-2d --test integration rust_scripting_boundary:: -- --test-threads=1

# native_replication
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.native-replication", "timeout=600", "host=per-host", "kind=libtest")]
net-native-replication:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test integration --features ffi-quic,insecure-skip-verify,dimension-2d -- native_replication:: --test-threads=1

# native_script_rpc
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.native-script-rpc", "timeout=600", "host=per-host", "kind=libtest")]
net-native-script-rpc:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test native_script_rpc --features ffi-quic,insecure-skip-verify,dimension-2d -- --test-threads=1

# Rust-only script transport, input receipts, and reconnect
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.native-transport", "timeout=600", "host=per-host", "kind=libtest")]
net-native-transport:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --no-default-features --features native-script-replication,interest,dimension-2d,dimension-3d --test native_script_rpc transport:: -- --test-threads=1

# script method dispatch and callback transactions
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.script-dispatch", "timeout=600", "host=any", "kind=libtest")]
net-script-dispatch:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-core --lib --features managed,dimension-2d,dimension-3d managed_dispatch -- --test-threads=1

# transactional script RPC registration
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.script-rpc-registry", "timeout=600", "host=any", "kind=libtest")]
net-script-rpc-registry:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-core --lib --features managed,dimension-2d,dimension-3d rpc_registry_tests -- --test-threads=1

# reachable script reference contracts
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.script-network-schema", "timeout=600", "host=any", "kind=libtest")]
net-script-network-schema:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-core --lib --features managed,dimension-2d,dimension-3d reference_table:: -- --test-threads=1

# managed RPC registration ABI
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.script-rpc-ffi", "timeout=600", "host=per-host", "kind=libtest")]
net-script-rpc-ffi:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-ffi --lib --features dimension-2d,dimension-3d ffi::script::rpc -- --test-threads=1

# managed script field packet data plane
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.script-packet-ffi", "timeout=600", "host=per-host", "kind=libtest")]
net-script-packet-ffi:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-ffi --lib --features dimension-2d,dimension-3d ffi::script::packet -- --test-threads=1

# managed node asset identity and instantiation
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.node-asset-ffi", "timeout=600", "host=per-host", "kind=libtest")]
net-node-asset-ffi:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-ffi --lib --features dimension-2d,dimension-3d ffi::node_asset -- --test-threads=1

# generated browser world bridge
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.browser-bindings", "timeout=600", "host=per-host", "kind=libtest")]
net-browser-bindings:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-bindgen --lib emit_web_bridge -- --test-threads=1

# headless Rust server with networking
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.headless-native-sdk", "timeout=600", "host=per-host")]
net-headless-native-sdk:
    env -u CARGO_BUILD_TARGET cargo check --locked -p acacia-runtime --no-default-features --features server,scripting-rs,acacia-networking,dimension-2d

# Rust-only server installs world replication
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.headless-runtime", "timeout=600", "host=per-host", "kind=libtest")]
net-headless-runtime:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-runtime --no-default-features --features server,scripting-rs,acacia-networking,dimension-2d --lib network_package_installs_an_inert_world_session -- --test-threads=1

# Rust server loads assets through the installed host
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.native-host-assets", "timeout=600", "host=per-host", "kind=libtest")]
net-native-host-assets:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-runtime --no-default-features --features server,scripting-rs,acacia-networking,dimension-2d --lib native_host_loads_assets_through_its_installed_seam -- --test-threads=1

# WebSocket world bridge without QUIC
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.websocket-only-sdk", "timeout=600", "host=per-host")]
net-websocket-only-sdk:
    env -u CARGO_BUILD_TARGET cargo check --locked -p acacia-net --no-default-features --features ffi,websocket,dimension-2d

# native libraries for network API tests
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.managed-native-ffi", "timeout=1800", "host=per-host")]
net-managed-native-ffi:
    .config/just/managed-native-ffi --network

# C# networking APIs and native listeners
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.managed-api", "timeout=600", "host=per-host", "kind=dotnet", "resource=dotnet-output")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-network-ffi")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
net-managed-api: net-managed-native-ffi
    rm -f target/acacia-dev/dotnet-test-results/net.managed-api/results.trx
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo --artifacts-path target/acacia-dev/managed-network-api --filter 'FullyQualifiedName~NetworkingIntegrationTests|FullyQualifiedName~NetworkAuthenticationTests|FullyQualifiedName~NetworkAbiTests|FullyQualifiedName~ScriptDispatchPacketTests|FullyQualifiedName~ScriptImplicitWriteBatchTests|FullyQualifiedName~ScriptOwnerCacheEpochTests|FullyQualifiedName~ScriptReferenceTransactionPacketTests|FullyQualifiedName~ScriptReferenceHandleInstallTests|FullyQualifiedName~NetworkingGenerator|FullyQualifiedName~SourceGeneratorTests.EcsFieldManifest|FullyQualifiedName~SourceGeneratorTests.BehaviourRegistrationGenerator_RejectsReplicationOutsideNativeEcsStorage' -p:AcaciaSkipNativeBuild=true -p:SkipCargoBuildForTests=true -p:VSTestNoBuild=false '-p:VSTestTestCaseFilter=FullyQualifiedName~NetworkingIntegrationTests|FullyQualifiedName~NetworkAuthenticationTests|FullyQualifiedName~NetworkAbiTests|FullyQualifiedName~ScriptDispatchPacketTests|FullyQualifiedName~ScriptImplicitWriteBatchTests|FullyQualifiedName~ScriptOwnerCacheEpochTests|FullyQualifiedName~ScriptReferenceTransactionPacketTests|FullyQualifiedName~ScriptReferenceHandleInstallTests|FullyQualifiedName~NetworkingGenerator|FullyQualifiedName~SourceGeneratorTests.EcsFieldManifest|FullyQualifiedName~SourceGeneratorTests.BehaviourRegistrationGenerator_RejectsReplicationOutsideNativeEcsStorage' --logger 'console;verbosity=detailed' --results-directory target/acacia-dev/dotnet-test-results/net.managed-api --logger 'trx;LogFileName=results.trx'

# C# Engine browser network contract tests
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.managed-browser", "timeout=300", "host=per-host", "kind=dotnet", "resource=dotnet-output")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-network-ffi")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
net-managed-browser: net-managed-native-ffi
    rm -f target/acacia-dev/dotnet-test-results/net.managed-browser/results.trx
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo --artifacts-path target/acacia-dev/managed-network-browser-contract --filter 'FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_|FullyQualifiedName~WebSocketFramesMatchNativeCodec' -p:AcaciaBrowser=true -p:AcaciaSkipNativeBuild=true -p:SkipCargoBuildForTests=true -p:VSTestNoBuild=false '-p:VSTestTestCaseFilter=FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_|FullyQualifiedName~WebSocketFramesMatchNativeCodec' --logger 'console;verbosity=detailed' --results-directory target/acacia-dev/dotnet-test-results/net.managed-browser --logger 'trx;LogFileName=results.trx'

# compiled C# node asset spawn and rollback
[group("network-integration"), group("host")]
[metadata("id=net.clr-node-spawn", "timeout=1800", "host=per-host", "kind=libtest", "resource=dotnet-output")]
net-clr-node-spawn:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-script-cs --features dotnet,acacia-core,dimension-2d,dimension-3d,acacia-collections --test script_lifecycle serialized_asset_ref_nodeasset_loads_and_instantiates -- --exact --test-threads=1

# compiled C# reparent under a node spawned in the same callback
[group("network-integration"), group("host")]
[metadata("id=net.clr-node-reparent", "timeout=1800", "host=per-host", "kind=libtest", "resource=dotnet-output")]
net-clr-node-reparent:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-script-cs --features dotnet,acacia-core,dimension-2d,dimension-3d,acacia-collections --test script_lifecycle reparent_under_a_pending_parent_keeping_world_pose_throws_before_queueing -- --exact --test-threads=1

# compiled C# clone under a node spawned in the same callback
[group("network-integration"), group("host")]
[metadata("id=net.clr-node-clone", "timeout=1800", "host=per-host", "kind=libtest", "resource=dotnet-output")]
net-clr-node-clone:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-script-cs --features dotnet,acacia-core,dimension-2d,dimension-3d,acacia-collections --test script_lifecycle clone_under_a_pending_parent_with_a_pose_throws_without_leaving_a_clone -- --exact --test-threads=1

# compiled C# asset replication and hydrated Awake state
[group("network-integration"), group("host")]
[metadata("id=net.clr-asset-replication", "timeout=1800", "host=per-host", "kind=libtest", "resource=dotnet-output")]
net-clr-asset-replication:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-script-cs --features dotnet,acacia-networking,dimension-2d,dimension-3d,acacia-collections --test script_lifecycle network::compiled_clr_asset_replication_preserves_initial_state_before_awake -- --exact --test-threads=1

# authority
[group("network-integration"), group("host")]
[metadata("id=net.authority", "timeout=600", "host=per-host", "kind=libtest")]
net-authority:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test integration --features ffi-quic,insecure-skip-verify,dimension-2d authority:: -- --test-threads=1

# core
[group("network-integration"), group("host")]
[metadata("id=net.core", "timeout=600", "host=per-host", "kind=libtest")]
net-core:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test integration --features ffi-quic,insecure-skip-verify,dimension-2d net_core:: -- --test-threads=1

# ffi
[group("network-integration"), group("host")]
[metadata("id=net.ffi", "timeout=600", "host=per-host", "kind=libtest")]
net-ffi:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test integration --features ffi-quic,insecure-skip-verify,dimension-2d ffi:: -- --test-threads=1

# integration
[group("network-integration"), group("host")]
[metadata("id=net.transports", "timeout=600", "host=per-host", "kind=libtest")]
net-transports:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test integration --features ffi-quic,insecure-skip-verify,dimension-2d cross_module:: -- --test-threads=1

# interpolation
[group("network-integration"), group("host")]
[metadata("id=net.interpolation", "timeout=600", "host=per-host", "kind=libtest")]
net-interpolation:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test integration --features ffi-quic,insecure-skip-verify,dimension-2d interpolation:: -- --test-threads=1

# managed_play_admission
[group("network-integration"), group("host")]
[metadata("id=net.managed-admission", "timeout=600", "host=per-host", "kind=libtest")]
net-managed-admission:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test managed_play_admission --features ffi-quic,insecure-skip-verify,dimension-2d -- --test-threads=1

# prediction
[group("network-integration"), group("host")]
[metadata("id=net.prediction", "timeout=600", "host=per-host", "kind=libtest")]
net-prediction:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test integration --features ffi-quic,insecure-skip-verify,dimension-2d prediction:: -- --test-threads=1

# replication
[group("network-integration"), group("host")]
[metadata("id=net.replication", "timeout=600", "host=per-host", "kind=libtest")]
net-replication:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test integration --features ffi-quic,insecure-skip-verify,dimension-2d replication:: -- --test-threads=1

# replication_budget
[group("network-integration"), group("host")]
[metadata("id=net.replication-budgets", "timeout=600", "host=per-host", "kind=libtest")]
net-replication-budgets:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test integration --features ffi-quic,insecure-skip-verify,dimension-2d replication_budget:: -- --test-threads=1

# rpc
[group("network-integration"), group("host")]
[metadata("id=net.rpc", "timeout=600", "host=per-host", "kind=libtest")]
net-rpc:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test integration --features ffi-quic,insecure-skip-verify,dimension-2d rpc:: -- --test-threads=1

# schedule_ordering
[group("network-integration"), group("host")]
[metadata("id=net.schedule-ordering", "timeout=600", "host=per-host", "kind=libtest")]
net-schedule-ordering:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test integration --features ffi-quic,insecure-skip-verify,dimension-2d schedule_ordering:: -- --test-threads=1

# w45_review
[group("network-integration"), group("host")]
[metadata("id=net.transport-regressions", "timeout=600", "host=per-host", "kind=libtest")]
net-transport-regressions:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-net --test integration --features ffi-quic,insecure-skip-verify,dimension-2d w45_review:: -- --test-threads=1

# pinned builder and reusable server runtime bases
[group("network-extended"), group("linux")]
[metadata("id=net.server-base-images", "timeout=0", "host=linux-x86_64", "kind=libtest", "resource=dotnet-output,acacia-cli-bin,server-images")]
net-server-base-images:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-cli --test integration server_images::server_base_images -- --ignored --exact --test-threads=1 --nocapture

# publish tested images through a temporary local registry
[group("network-extended"), group("linux")]
[metadata("id=net.image-publish", "timeout=0", "host=linux-x86_64", "kind=libtest", "resource=dotnet-output,acacia-cli-bin,server-images")]
net-image-publish:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-cli --test integration server_images::registry::tested_images_publish_by_digest -- --ignored --exact --test-threads=1 --nocapture

# Rust, CoreCLR, and mixed images with WebAssembly gameplay
[group("network-extended"), group("linux")]
[metadata("id=net.server-images", "timeout=0", "host=linux-x86_64", "probe=chrome-for-testing", "kind=libtest", "resource=dotnet-output,acacia-cli-bin,server-images")]
net-server-images:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-cli --test integration server_images::server_images -- --ignored --exact --test-threads=1 --nocapture

# packaged server Kubernetes lifecycle
[group("network-extended"), group("linux")]
[metadata("id=net.kubernetes", "timeout=0", "host=linux-x86_64", "kind=libtest", "resource=dotnet-output,acacia-cli-bin,server-images")]
net-kubernetes:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-cli --test integration server_images::server_kubernetes -- --ignored --exact --test-threads=1 --nocapture

# network impairment conformance
[group("network-extended"), group("linux")]
[metadata("id=net.impairment", "timeout=1800", "host=linux-x86_64", "probe=linux-network-isolation", "resource=dotnet-output,acacia-cli-bin", "kind=libtest")]
[env("RUST_TEST_THREADS", "1")]
net-impairment:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-cli --test net_impairment net_impairment -- --ignored --exact --test-threads=1 --nocapture

# Native plugin fields traverse the actual canonical replication codec.
[group("network-integration"), group("network-fast"), group("any")]
[metadata("id=net.native-script-field-codec", "timeout=600", "host=any", "kind=libtest")]
net-native-script-field-codec:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-script-rs --features replication --test plugin field_access::native_fields_round_trip_through_the_canonical_script_codec -- --exact --test-threads=1

# A 2D node keeps its world pose when reparented under a general node.
[group("network-integration"), group("network-fast"), group("host")]
[metadata("id=net.managed-reparent-2d", "timeout=600", "host=per-host", "kind=libtest", "resource=dotnet-output")]
net-managed-reparent-2d:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-script-cs --features dotnet,acacia-core,dimension-2d,dimension-3d,acacia-collections --test script_lifecycle reparent_2d_under_a_general_node_keeps_the_world_pose -- --exact --test-threads=1
