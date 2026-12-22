# network protocol and replication units
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.protocol-unit", "timeout=600", "host=per-host", "kind=libtest")]
net-protocol-unit:
    cargo test --locked -p acacia-net --lib --features script-bridge,insecure-skip-verify,dimension-2d

# Rust scripting storage and generated replication bindings
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.native-script-sdk", "timeout=600", "host=any", "kind=libtest")]
net-native-script-sdk:
    cargo test --locked -p acacia-script-host --lib

# Rust callback reservations and rollback
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.script-commands-native", "timeout=600", "host=per-host", "kind=libtest")]
net-script-commands-native:
    cargo test --locked -p acacia-scripting-core --no-default-features --features std --lib script_commands::

# managed callback reservations and rollback
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.script-commands-managed", "timeout=600", "host=per-host", "kind=libtest")]
net-script-commands-managed:
    cargo test --locked -p acacia-scripting-core --features managed,dimension-2d,dimension-3d --lib script_commands::

# release-mode managed script insertion and retirement
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.managed-storage-release", "timeout=600", "host=per-host", "kind=libtest")]
net-managed-storage-release:
    cargo test --locked --release -p acacia-scripting-core --features managed,dimension-2d,dimension-3d --lib managed_script_store::

# shared fixed simulation time for both scripting hosts
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.script-clock", "timeout=600", "host=per-host", "kind=libtest")]
net-script-clock:
    cargo test --locked -p acacia-script-time --lib --all-features time::

# mixed script lifecycle simulation clock
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.script-clock-dispatch", "timeout=600", "host=per-host", "kind=libtest")]
net-script-clock-dispatch:
    cargo test --locked -p acacia-scripting-ffi --lib --features dimension-2d,dimension-3d,acacia-ecs/parallel lifecycle_graph

# Rust-only deferred node asset spawning
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.node-commands-native", "timeout=600", "host=per-host", "kind=libtest")]
net-node-commands-native:
    cargo test --locked -p acacia-scripting-ffi --no-default-features --features dimension-2d,dimension-3d --test integration script_spawn::

# managed deferred node asset spawning
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.node-commands-managed", "timeout=600", "host=per-host", "kind=libtest")]
net-node-commands-managed:
    cargo test --locked -p acacia-scripting-ffi --features dimension-2d,dimension-3d --test integration script_spawn::

# native script asset operations and deferred spawning
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.native-asset-api", "timeout=600", "host=any", "kind=libtest")]
net-native-asset-api:
    cargo test --locked -p acacia-script-host --features assets,dimension-2d,dimension-3d --lib assets

# node asset identities, hierarchy, and rollback
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.node-spawn", "timeout=600", "host=any", "kind=libtest")]
net-node-spawn:
    cargo test --locked -p acacia-node --lib load::tests::

# Rust-only node asset script references
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.native-node-spawn", "timeout=600", "host=any", "kind=libtest")]
net-native-node-spawn:
    cargo test --locked -p acacia-node --no-default-features --features std,scripting,dimension-2d --test integration rust_scripting_boundary::

# native_replication
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.native-replication", "timeout=600", "host=per-host", "kind=libtest")]
net-native-replication:
    cargo test --locked -p acacia-net --test integration --features script-bridge,insecure-skip-verify,dimension-2d -- native_replication::

# native_script_rpc
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.native-script-rpc", "timeout=600", "host=per-host", "kind=libtest")]
net-native-script-rpc:
    cargo test --locked -p acacia-net --test native_script_rpc --features script-bridge,insecure-skip-verify,dimension-2d

# Rust-only script transport, input receipts, and reconnect
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.native-transport", "timeout=600", "host=per-host", "kind=libtest")]
net-native-transport:
    cargo test --locked -p acacia-net --no-default-features --features native-script-replication,interest,dimension-2d,dimension-3d --test native_script_rpc transport::

# script method dispatch and callback transactions
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.script-dispatch", "timeout=600", "host=per-host", "kind=libtest")]
net-script-dispatch:
    cargo test --locked -p acacia-scripting-core --lib --features managed,dimension-2d,dimension-3d managed_dispatch

# transactional script RPC registration
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.script-rpc-registry", "timeout=600", "host=per-host", "kind=libtest")]
net-script-rpc-registry:
    cargo test --locked -p acacia-scripting-core --lib --features managed,dimension-2d,dimension-3d rpc_registry_tests

# reachable script reference contracts
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.script-network-schema", "timeout=600", "host=per-host", "kind=libtest")]
net-script-network-schema:
    cargo test --locked -p acacia-script-fields --lib --features managed,dimension-2d,dimension-3d reference_table::

# managed RPC registration ABI
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.script-rpc-ffi", "timeout=600", "host=per-host", "kind=libtest")]
net-script-rpc-ffi:
    cargo test --locked -p acacia-scripting-ffi --lib --features dimension-2d,dimension-3d ffi::script::rpc

# managed script field packet data plane
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.script-packet-ffi", "timeout=600", "host=per-host", "kind=libtest")]
net-script-packet-ffi:
    cargo test --locked -p acacia-scripting-ffi --lib --features dimension-2d,dimension-3d ffi::script::packet

# managed node asset identity and instantiation
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.node-asset-ffi", "timeout=600", "host=per-host", "kind=libtest")]
net-node-asset-ffi:
    cargo test --locked -p acacia-scripting-ffi --lib --features dimension-2d,dimension-3d ffi::node_asset

# generated browser world bridge
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.browser-bindings", "timeout=600", "host=dev-only-host", "kind=libtest")]
net-browser-bindings:
    cargo test --locked -p acacia-bindgen --lib emit_web_bridge

# headless Rust server with networking
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.headless-native-sdk", "timeout=600", "host=per-host", "packages=acacia-networking")]
net-headless-native-sdk:
    cargo check --locked -p acacia-runtime --no-default-features --features server,scripting-rs,acacia-networking,dimension-2d

# Rust-only server installs world replication
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.headless-runtime", "timeout=600", "host=per-host", "kind=libtest", "packages=acacia-networking")]
net-headless-runtime:
    cargo test --locked -p acacia-runtime --no-default-features --features server,scripting-rs,acacia-networking,dimension-2d --lib network_package_installs_an_inert_world_session

# Rust server loads exactly the asset types its packages declare
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.runtime-asset-types", "timeout=600", "host=per-host", "kind=libtest", "packages=acacia-tilemap")]
net-runtime-asset-types:
    cargo test --locked -p acacia-runtime --no-default-features --features server,acacia-core,internal-server-tilemap,test-support --lib tests::asset_types::

# Rust server loads assets through the installed host
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.native-host-assets", "timeout=600", "host=per-host", "kind=libtest")]
net-native-host-assets:
    cargo test --locked -p acacia-runtime --no-default-features --features server,scripting-rs,dimension-2d --lib native_host_loads_assets_through_its_installed_seam

# WebSocket world bridge without QUIC
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.websocket-only-sdk", "timeout=600", "host=per-host")]
net-websocket-only-sdk:
    cargo check --locked -p acacia-net-ffi --no-default-features --features websocket,acacia-net/dimension-2d

# native libraries for network API tests
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.managed-native-ffi", "timeout=1800", "host=per-host")]
net-managed-native-ffi:
    .config/just/managed-native-ffi --network

# C# networking APIs and native listeners
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.managed-api", "timeout=600", "host=per-host", "kind=dotnet", "resource=dotnet-output", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-network-ffi")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
net-managed-api: net-managed-native-ffi
    rm -f target/acacia-dev/dotnet-test-results/net.managed-api/results.trx
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo --artifacts-path target/acacia-dev/managed-network-api --filter 'FullyQualifiedName~NetworkingIntegrationTests|FullyQualifiedName~NetworkAuthenticationTests|FullyQualifiedName~NetworkAbiTests|FullyQualifiedName~NetworkLaunchTests|FullyQualifiedName~ScriptDispatchPacketTests|FullyQualifiedName~ScriptImplicitWriteBatchTests|FullyQualifiedName~ScriptOwnerCacheEpochTests|FullyQualifiedName~ScriptReferenceTransactionPacketTests|FullyQualifiedName~ScriptReferenceHandleInstallTests|FullyQualifiedName~NetworkingGenerator|FullyQualifiedName~SourceGeneratorTests.EcsFieldManifest|FullyQualifiedName~SourceGeneratorTests.BehaviourRegistrationGenerator_RejectsReplicationOutsideNativeEcsStorage' -p:VSTestNoBuild=false '-p:VSTestTestCaseFilter=FullyQualifiedName~NetworkingIntegrationTests|FullyQualifiedName~NetworkAuthenticationTests|FullyQualifiedName~NetworkAbiTests|FullyQualifiedName~NetworkLaunchTests|FullyQualifiedName~ScriptDispatchPacketTests|FullyQualifiedName~ScriptImplicitWriteBatchTests|FullyQualifiedName~ScriptOwnerCacheEpochTests|FullyQualifiedName~ScriptReferenceTransactionPacketTests|FullyQualifiedName~ScriptReferenceHandleInstallTests|FullyQualifiedName~NetworkingGenerator|FullyQualifiedName~SourceGeneratorTests.EcsFieldManifest|FullyQualifiedName~SourceGeneratorTests.BehaviourRegistrationGenerator_RejectsReplicationOutsideNativeEcsStorage' --logger 'console;verbosity=detailed' --results-directory target/acacia-dev/dotnet-test-results/net.managed-api --logger 'trx;LogFileName=results.trx'

# C# Engine browser network contract tests
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.managed-browser", "timeout=300", "host=per-host", "kind=dotnet", "resource=dotnet-output", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-network-ffi")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
net-managed-browser: net-managed-native-ffi
    rm -f target/acacia-dev/dotnet-test-results/net.managed-browser/results.trx
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo --artifacts-path target/acacia-dev/managed-network-browser-contract --filter 'FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_|FullyQualifiedName~WebSocketFramesMatchNativeCodec' -p:AcaciaBrowser=true -p:VSTestNoBuild=false '-p:VSTestTestCaseFilter=FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_|FullyQualifiedName~WebSocketFramesMatchNativeCodec' --logger 'console;verbosity=detailed' --results-directory target/acacia-dev/dotnet-test-results/net.managed-browser --logger 'trx;LogFileName=results.trx'

# compiled C# node asset spawn and rollback
[private, group("network-integration")]
[metadata("id=net.clr-node-spawn", "timeout=1800", "host=per-host", "kind=libtest", "resource=dotnet-output", "needs=dotnet")]
net-clr-node-spawn:
    cargo test --locked -p acacia-script-cs --no-default-features --features test-harness,acacia-core,dimension-2d,dimension-3d --test script_lifecycle serialized_asset_ref_nodeasset_loads_and_instantiates -- --exact

# compiled C# reparent under a node spawned in the same callback
[private, group("network-integration")]
[metadata("id=net.clr-node-reparent", "timeout=1800", "host=per-host", "kind=libtest", "resource=dotnet-output", "needs=dotnet")]
net-clr-node-reparent:
    cargo test --locked -p acacia-script-cs --no-default-features --features test-harness,acacia-core,dimension-2d,dimension-3d --test script_lifecycle reparent_under_a_pending_parent_keeping_world_pose_throws_before_queueing -- --exact

# compiled C# clone under a node spawned in the same callback
[private, group("network-integration")]
[metadata("id=net.clr-node-clone", "timeout=1800", "host=per-host", "kind=libtest", "resource=dotnet-output", "needs=dotnet")]
net-clr-node-clone:
    cargo test --locked -p acacia-script-cs --no-default-features --features test-harness,acacia-core,dimension-2d,dimension-3d --test script_lifecycle clone_under_a_pending_parent_with_a_pose_throws_without_leaving_a_clone -- --exact

# compiled C# asset replication and hydrated Awake state
[private, group("network-integration")]
[metadata("id=net.clr-asset-replication", "timeout=1800", "host=per-host", "kind=libtest", "resource=dotnet-output", "needs=dotnet", "packages=acacia-networking")]
net-clr-asset-replication:
    cargo test --locked -p acacia-net-ffi --features quic,websocket --test clr_replication compiled_clr_asset_replication_preserves_initial_state_before_awake -- --exact

# authority
[private, group("network-integration")]
[metadata("id=net.authority", "timeout=600", "host=per-host", "kind=libtest")]
net-authority:
    cargo test --locked -p acacia-net --test integration --features script-bridge,insecure-skip-verify,dimension-2d authority::

# core
[private, group("network-integration")]
[metadata("id=net.core", "timeout=600", "host=per-host", "kind=libtest")]
net-core:
    cargo test --locked -p acacia-net --test integration --features script-bridge,insecure-skip-verify,dimension-2d net_core::

# core with QUIC as the only transport
[private, group("network-integration")]
[metadata("id=net.core-quic", "timeout=600", "host=per-host", "kind=libtest")]
net-core-quic:
    cargo test --locked -p acacia-net --test integration --no-default-features --features quic net_core::

# core with WebSocket as the only transport
[private, group("network-integration")]
[metadata("id=net.core-websocket", "timeout=600", "host=per-host", "kind=libtest")]
net-core-websocket:
    cargo test --locked -p acacia-net --test integration --no-default-features --features websocket net_core::

# ffi
[private, group("network-integration")]
[metadata("id=net.ffi", "timeout=600", "host=per-host", "kind=libtest")]
net-ffi:
    cargo test --locked -p acacia-net-ffi --test integration --features quic,websocket ffi::

# integration
[private, group("network-integration")]
[metadata("id=net.transports", "timeout=600", "host=per-host", "kind=libtest")]
net-transports:
    cargo test --locked -p acacia-net --test integration --features script-bridge,insecure-skip-verify,dimension-2d cross_module::

# interpolation
[private, group("network-integration")]
[metadata("id=net.interpolation", "timeout=600", "host=per-host", "kind=libtest")]
net-interpolation:
    cargo test --locked -p acacia-net --test integration --features script-bridge,insecure-skip-verify,dimension-2d interpolation::

# managed_play_admission
[private, group("network-integration")]
[metadata("id=net.managed-admission", "timeout=600", "host=per-host", "kind=libtest")]
net-managed-admission:
    cargo test --locked -p acacia-net-ffi --test managed_play_admission --features quic,websocket

# prediction
[private, group("network-integration")]
[metadata("id=net.prediction", "timeout=600", "host=per-host", "kind=libtest")]
net-prediction:
    cargo test --locked -p acacia-net --test integration --features script-bridge,insecure-skip-verify,dimension-2d prediction::

# replication
[private, group("network-integration")]
[metadata("id=net.replication", "timeout=600", "host=per-host", "kind=libtest")]
net-replication:
    cargo test --locked -p acacia-net --test integration --features script-bridge,insecure-skip-verify,dimension-2d replication::

# replication_budget
[private, group("network-integration")]
[metadata("id=net.replication-budgets", "timeout=600", "host=per-host", "kind=libtest")]
net-replication-budgets:
    cargo test --locked -p acacia-net --test integration --features script-bridge,insecure-skip-verify,dimension-2d replication_budget::

# rpc
[private, group("network-integration")]
[metadata("id=net.rpc", "timeout=600", "host=per-host", "kind=libtest")]
net-rpc:
    cargo test --locked -p acacia-net --test integration --features script-bridge,insecure-skip-verify,dimension-2d rpc::

# schedule_ordering
[private, group("network-integration")]
[metadata("id=net.schedule-ordering", "timeout=600", "host=per-host", "kind=libtest")]
net-schedule-ordering:
    cargo test --locked -p acacia-net --test integration --features script-bridge,insecure-skip-verify,dimension-2d schedule_ordering::

# w45_review
[private, group("network-integration")]
[metadata("id=net.transport-regressions", "timeout=600", "host=per-host", "kind=libtest")]
net-transport-regressions:
    cargo test --locked -p acacia-net --test integration --features script-bridge,insecure-skip-verify,dimension-2d w45_review::

# pinned builder and reusable server runtime bases
[private, metadata("id=net.server-base-images", "timeout=0", "host=net", "probe=oci-engine", "kind=libtest", "resource=dotnet-output,acacia-cli-bin,server-images")]
net-server-base-images:
    cargo test --locked -p acacia-cli --no-default-features --test integration server_images::server_base_images -- --ignored --exact --nocapture

# publish tested images through a temporary local registry
[private, metadata("id=net.image-publish", "timeout=0", "host=net", "probe=oci-engine", "kind=libtest", "resource=dotnet-output,acacia-cli-bin,server-images")]
net-image-publish:
    cargo test --locked -p acacia-cli --no-default-features --test integration server_images::registry::tested_images_publish_by_digest -- --ignored --exact --nocapture

# Rust, CoreCLR, and mixed images with WebAssembly gameplay
[private, metadata("id=net.server-images", "timeout=0", "host=net", "probe=oci-engine,chrome-for-testing", "kind=libtest", "resource=dotnet-output,acacia-cli-bin,server-images", "needs=chrome-for-testing,dotnet")]
net-server-images:
    cargo test --locked -p acacia-cli --no-default-features --test integration server_images::server_images -- --ignored --exact --nocapture

# packaged server Kubernetes lifecycle
[private, metadata("id=net.kubernetes", "timeout=0", "host=net", "probe=oci-engine,kind,kubectl", "kind=libtest", "resource=dotnet-output,acacia-cli-bin,server-images", "needs=dotnet")]
net-kubernetes:
    cargo test --locked -p acacia-cli --no-default-features --test integration server_images::server_kubernetes -- --ignored --exact --nocapture

# network impairment conformance
[private, group("network-extended")]
[metadata("id=net.impairment", "timeout=1800", "host=linux-x86_64", "probe=linux-network-isolation,gpu-adapter-any", "resource=dotnet-output,gpu,acacia-cli-bin", "kind=libtest", "needs=dotnet", "packages=acacia-rendering")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
net-impairment:
    cargo test --locked -p acacia-cli --no-default-features --features acacia-rendering --test net_impairment net_impairment -- --ignored --exact --nocapture

# Native plugin fields traverse the actual canonical replication codec.
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.native-script-field-codec", "timeout=600", "host=any", "kind=libtest")]
net-native-script-field-codec:
    cargo test --locked -p acacia-script-rs --features replication --test plugin field_access::native_fields_round_trip_through_the_canonical_script_codec -- --exact

# A 2D node keeps its world pose when reparented under a general node.
[private, group("network-integration"), group("network-fast")]
[metadata("id=net.managed-reparent-2d", "timeout=600", "host=per-host", "kind=libtest", "resource=dotnet-output", "needs=dotnet")]
net-managed-reparent-2d:
    cargo test --locked -p acacia-script-cs --no-default-features --features test-harness,acacia-core,dimension-2d,dimension-3d --test script_lifecycle reparent_2d_under_a_general_node_keeps_the_world_pose -- --exact
