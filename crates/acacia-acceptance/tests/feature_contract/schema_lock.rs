use std::path::PathBuf;

use acacia_acceptance::{
    validate_feature_metadata, OracleIndependence, PlatformTarget, RandomnessControl,
    RequirementCriticality, ScenarioMetadata,
};
use cucumber::gherkin::{Feature, GherkinEnv};

pub(super) fn assert_closed_schema_lock(metadata: &[ScenarioMetadata]) -> Result<(), String> {
    let expected = [
        "asset_lifecycle.feature\t19\tRuntime asset lifecycle\tReload uses the loader catalogued for the asset suffix\tasset-reload-loader-selection-001\truntime.assets.reload-loader-selection\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tasset-server\t-\tordinary",
        "asset_lifecycle.feature\t31\tRuntime asset lifecycle\tAn incompatible reload preserves the prior loaded content\tasset-failed-reload-preservation-001\truntime.assets.failed-reload-preservation\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tasset-server\t-\tordinary",
        "asset_lifecycle.feature\t8\tRuntime asset lifecycle\tSynchronous and asynchronous loads match the reviewed diamond graph\tasset-sync-async-parity-001\truntime.assets.sync-async-parity\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tasset-server\t-\tordinary",
        "build_platform.feature\t27\tBuild and platform packaging\tHost profile selection rejects invalid requests before any output\tbuild-host-invalid-request-001\tbuild.host.invalid-rollback\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcli-process\tcomplete-descendant-containment\tbare-without-profile@3,explicit-unwind@5,non-bare-triple@4,reserved-name@2,server-host@6,std-heap-bytes@8,unknown-host@1,unsupported-target@7",
        "build_platform.feature\t51\tBuild and platform packaging\tAndroid arm64 packaging stages the exact producer artifacts\tbuild-android-staging-001\tbuild.android.staging\trequired\tstructural-inspection\tindependently-derived\tautomated\tnone\tnone\tplatform\tandroid-arm64\tplatform-build\tcomplete-descendant-containment,android-toolchain\tordinary",
        "build_platform.feature\t64\tBuild and platform packaging\tA Web release bundle exposes the real runtime entry and exact producer inventory\tbuild-web-export-001\tbuild.web.export\trequired\tstructural-inspection\tindependently-derived\tautomated\tnone\tnone\tplatform\tweb-wasm32\tplatform-build\tcomplete-descendant-containment,web-toolchain\tordinary",
        "build_platform.feature\t9\tBuild and platform packaging\tInvalid build requests fail before publishing any output\tbuild-invalid-request-001\tbuild.request.invalid-rollback\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcli-process\tcomplete-descendant-containment\tinvalid-profile@2,invalid-target@1",
        "editor_hierarchy.feature\t22\tUnix editor hierarchy UI\tA mixed-dimension hierarchy drop is rejected atomically\teditor-hierarchy-invalid-dimension-001\teditor.hierarchy.invalid-dimension\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-ui\tunix-editor-host,complete-descendant-containment\tordinary",
        "editor_hierarchy.feature\t9\tUnix editor hierarchy UI\tDragging a child before its parent promotes it to an ordered root\teditor-hierarchy-multiple-roots-001\teditor.hierarchy.multiple-roots\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-ui\tunix-editor-host,complete-descendant-containment\tordinary",
        "editor_session.feature\t28\tUnix editor sessions\tUndo and redo preserve one transaction identity\teditor-history-undo-redo-001\teditor.history.undo-redo\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-session\tunix-editor-host\tordinary",
        "editor_session.feature\t40\tUnix editor sessions\tSaving and reopening preserves reviewed disk bytes and semantics\teditor-save-reopen-001\teditor.session.save-reopen\trequired\tround-trip\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-session\tunix-editor-host\tordinary",
        "editor_session.feature\t53\tUnix editor sessions\tDirect control and one long-lived NDJSON process match the reviewed sequence\teditor-ndjson-parity-001\teditor.session.ndjson-parity\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-session,editor-ndjson-process\tunix-editor-host,complete-descendant-containment\tordinary",
        "editor_session.feature\t67\tUnix editor sessions\tA malformed NDJSON rename request leaves every editor projection unchanged\teditor-malformed-route-rollback-001\teditor.route.malformed-rollback\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-session,editor-ndjson-process\tunix-editor-host,complete-descendant-containment\tordinary",
        "editor_session.feature\t9\tUnix editor sessions\tEach editor authoring action has its own reviewed transition\teditor-authoring-action-001\teditor.authoring.actions\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-session\tunix-editor-host\tcreate-top-level-node@1,disable-camera@4,enable-disabled-root@5,rename-camera@3,select-camera@2",
        "gpu_readback.feature\t22\tLow-level GPU texture readback\tReplacing a TextureStore target exposes no stale pre-replacement data\tgpu-resize-integrity-001\trender.gpu.resize-integrity\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\tgpu\t-\tgpu-readback\tgpu,complete-descendant-containment\tordinary",
        "gpu_readback.feature\t9\tLow-level GPU texture readback\tAn RGBA8 quadrant texture matches the independent CPU byte reference\tgpu-quadrant-readback-001\trender.gpu.quadrant-readback\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\tgpu\t-\tgpu-readback\tgpu,complete-descendant-containment\tordinary",
        "import_workflows.feature\t22\tUnix editor import workflows\tRejected model inputs publish no import state\timport-rejected-input-001\teditor.import.rejection\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\timport-process\tunix-editor-host,complete-descendant-containment\tmalformed-gltf@2,missing-dependency@3,unsupported-extension@1",
        "import_workflows.feature\t41\tUnix editor import workflows\tChanging terrain settings republishes the same asset identity with new output\timport-settings-reimport-001\teditor.import.settings-reimport\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\timport-process\tunix-editor-host,complete-descendant-containment\tordinary",
        "import_workflows.feature\t55\tUnix editor import workflows\tAn unchanged terrain reimport preserves every publication identity\timport-noop-reimport-001\teditor.import.noop-reimport\trequired\tmetamorphic\tindependently-derived\tautomated\tnone\tnone\teditor\t-\timport-process\tunix-editor-host,complete-descendant-containment\tordinary",
        "import_workflows.feature\t9\tUnix editor import workflows\tA textured glTF matches its hand-authored import projection\timport-supported-gltf-001\teditor.import.supported-gltf\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\teditor\t-\timport-process\tunix-editor-host,complete-descendant-containment\tordinary",
        "input_ui.feature\t20\tRuntime input and semantic UI\tA malformed custom input payload leaves frame state unchanged\truntime-input-malformed-rollback-001\truntime.input.malformed-rollback\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\tinput-frame\t-\tordinary",
        "input_ui.feature\t31\tRuntime input and semantic UI\tSemantic UI dispatch matches the reviewed geometry and focus model\truntime-ui-semantic-hit-testing-001\truntime.ui.semantic-hit-testing\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tsemantic-ui\t-\tancestor-clipping@1,disabled-state@3,focus-routing@4,z-order@2",
        "input_ui.feature\t8\tRuntime input and semantic UI\tSpace routes only to Jump on the reviewed input frames\truntime-input-frame-routing-001\truntime.input.frame-routing\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\tinput-frame\t-\tordinary",
        "managed_runtime.feature\t22\tManaged runtime boundaries\tA real managed script follows the reviewed two-frame self-destroy lifecycle\tmanaged-lifecycle-001\tmanaged.runtime.lifecycle\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\tmanaged\t-\tmanaged-coreclr\tcomplete-descendant-containment,native-ffi,dotnet\tordinary",
        "managed_runtime.feature\t35\tManaged runtime boundaries\tManaged scalar and string fields cross the public registration boundary exactly\tmanaged-field-boundary-001\tmanaged.runtime.field-boundary\trequired\texternal-conformance\tindependently-derived\tautomated\tnone\tnone\tmanaged\t-\tmanaged-coreclr\tcomplete-descendant-containment,native-ffi,dotnet\tordinary",
        "managed_runtime.feature\t9\tManaged runtime boundaries\tManaged play reports the reviewed ABI marker from the real editor assembly\tmanaged-abi-marker-001\tmanaged.runtime.abi-marker\tcritical\texternal-conformance\tindependently-derived\tautomated\tnone\tnone\tmanaged\t-\tmanaged-coreclr\tcomplete-descendant-containment,native-ffi,dotnet\tordinary",
        "managed_sdk.feature\t11\tAcacia-owned managed SDK\tA new C# package pins the exact Acacia SDK without downloading it\tmanaged-sdk-project-pin-001\tmanaged.sdk.project-pin\trequired\tstructural-inspection\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcli-process\t-\tordinary",
        "managed_sdk.feature\t23\tAcacia-owned managed SDK\tRepeated managed fixture builds share one verified Acacia-owned SDK\tmanaged-sdk-provision-001\tmanaged.sdk.acacia-owned-provisioning\tcritical\tstate-transition\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcli-process\t-\tordinary",
        "managed_sdk.feature\t41\tAcacia-owned managed SDK\tAn untrusted managed SDK archive is rejected before publication\tmanaged-sdk-rejection-001\tmanaged.sdk.untrusted-archive-rejection\tcritical\treference-model\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcli-process\t-\tpath-traversal@2,sha512-mismatch@1,version-mismatch@3",
        "managed_sdk.feature\t63\tAcacia-owned managed SDK\tA Rust-only project never requests or provisions a managed SDK\tmanaged-sdk-rust-inert-001\tmanaged.sdk.rust-project-inert\trequired\tstructural-inspection\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcli-process\t-\tordinary",
        "native_scripting.feature\t21\tNative scripting boundaries\tAn unroutable authored script reports once without stopping later systems\truntime-unroutable-script-001\truntime.scripting.unroutable-diagnostic\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "native_scripting.feature\t35\tNative scripting boundaries\tA typed native attachment failure retries on the next frame\truntime-native-attachment-retry-001\truntime.scripting.attachment-retry\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\tcomplete-descendant-containment,native-ffi\tordinary",
        "native_scripting.feature\t9\tNative scripting boundaries\tA real native script follows the reviewed self-destroy lifecycle\truntime-native-script-lifecycle-001\truntime.scripting.native-lifecycle\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\tcomplete-descendant-containment,native-ffi\tordinary",
        "navigation.feature\t8\tNavigation query reference model\tSub-unit area costs select the independent Dijkstra route\truntime-navigation-sub-unit-costs-001\truntime.navigation.sub-unit-area-costs\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tnavigation-query\t-\tordinary",
        "network_replication.feature\t8\tDeterministic network replication\tOne deterministic loopback tick applies exactly one reviewed component delta\truntime-network-loopback-replication-001\truntime.network.loopback-replication\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\tnetwork\t-\truntime-play,loopback\t-\tordinary",
        "nostd_host.feature\t22\tNo-std host packaging\tA bare release stages the staticlib host with its reviewed C ABI surface\tbuild-nostd-bare-001\tbuild.nostd.bare-packaging\trequired\tstructural-inspection\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcli-process\tcomplete-descendant-containment,bare-toolchain\tordinary",
        "nostd_host.feature\t9\tNo-std host packaging\tA no-std desktop release stages only the content image and runs to a clean exit\tbuild-nostd-desktop-001\tbuild.nostd.desktop-packaging\trequired\tstructural-inspection\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcli-process\tcomplete-descendant-containment,native-ffi\tordinary",
        "package_resolution.feature\t22\tImmutable local package resolution\tA local package cycle fails without publication\tpackage-cycle-rejection-001\tpackages.resolution.cycle\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcli-process\tcomplete-descendant-containment\tordinary",
        "package_resolution.feature\t9\tImmutable local package resolution\tA local diamond resolves to one reviewed shared dependency\tpackage-diamond-resolution-001\tpackages.resolution.diamond\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcli-process\tcomplete-descendant-containment\tordinary",
        "persistence.feature\t20\tRuntime persistence\tLoading an independently authored save replaces live sentinel values\truntime-persistence-semantic-load-001\truntime.persistence.semantic-load\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tpersistence-store\t-\tordinary",
        "persistence.feature\t31\tRuntime persistence\tCorrupt save data leaves live state and slot bytes unchanged\truntime-persistence-corrupt-rollback-001\truntime.persistence.corrupt-rollback\tcritical\tstate-transition\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tpersistence-store\t-\tordinary",
        "persistence.feature\t44\tRuntime persistence\tA structurally valid unsupported save schema rolls back atomically\truntime-persistence-unsupported-schema-rollback-001\truntime.persistence.unsupported-schema-rollback\tcritical\texternal-conformance\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tpersistence-store\t-\tordinary",
        "persistence.feature\t8\tRuntime persistence\tSaving publishes the reviewed semantic state without mutating live state\truntime-persistence-semantic-save-001\truntime.persistence.semantic-save\trequired\texternal-conformance\tindependently-derived\tautomated\twall\tnone\theadless\t-\tpersistence-store\t-\tordinary",
        "platform_runtime.feature\t22\tTier-two runtime launches\tThe iOS runtime emits the reviewed three-frame semantic probe\tplatform-ios-runtime-launch-001\truntime.platform.ios-launch\trequired\texternal-conformance\tindependently-derived\tautomated\ttimestep:1/60\tnone\tplatform\tios\tplatform-build\tcomplete-descendant-containment,target-device\tordinary",
        "platform_runtime.feature\t35\tTier-two runtime launches\tThe Android runtime emits the reviewed three-frame semantic probe\tplatform-android-runtime-launch-001\truntime.platform.android-launch\trequired\texternal-conformance\tindependently-derived\tautomated\ttimestep:1/60\tnone\tplatform\tandroid\tplatform-build\tcomplete-descendant-containment,target-device\tordinary",
        "platform_runtime.feature\t9\tTier-two runtime launches\tThe Windows runtime emits the reviewed three-frame semantic probe\tplatform-windows-runtime-launch-001\truntime.platform.windows-launch\trequired\texternal-conformance\tindependently-derived\tautomated\ttimestep:1/60\tnone\tplatform\twindows\tplatform-build\tcomplete-descendant-containment,target-device\tordinary",
        "runtime_physics.feature\t19\tRuntime physics invariants\tA free body under zero gravity retains its authored transform\truntime-physics-zero-gravity-001\truntime.physics.zero-gravity-invariant\trequired\tmetamorphic\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "runtime_physics.feature\t8\tRuntime physics invariants\tPartitioning an equal fixed-frame count preserves the public projection\truntime-physics-frame-partition-001\truntime.physics.frame-partition-determinism\trequired\tmetamorphic\timplementation-coupled\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "runtime_play.feature\t20\tRuntime play sessions\tA fresh play session discards state from the prior session\truntime-play-reset-001\truntime.play-mode.authored-state-reset\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "runtime_play.feature\t33\tRuntime play sessions\tOne complete play lifecycle follows the reviewed state sequence\truntime-play-lifecycle-001\truntime.play-mode.lifecycle\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "runtime_play.feature\t8\tRuntime play sessions\tThe shared core sample matches its reviewed frame-five projection\truntime-play-smoke-001\truntime.play-mode.snapshot\tadvisory\tstructural-inspection\timplementation-coupled\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "rust_facade.feature\t11\tRust facade consumption\tA core-only Rust crate uses Acacia through one dependency\trust-facade-core-001\trust.facade.core-only\trequired\tstructural-inspection\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcargo-process\t-\tordinary",
        "rust_facade.feature\t24\tRust facade consumption\tThe default facade exposes the existing windowed 3D lane\trust-facade-default-001\trust.facade.default-selection\trequired\tstructural-inspection\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcargo-process\t-\tordinary",
        "rust_facade.feature\t36\tRust facade consumption\tA dimension-specific facade selection stays isolated\trust-facade-dimension-001\trust.facade.dimension-isolation\trequired\tstructural-inspection\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcargo-process\t-\tdimension-2d@1,dimension-3d@2",
        "rust_facade.feature\t53\tRust facade consumption\tA high-level facade feature activates its reviewed prerequisites\trust-facade-prerequisites-001\trust.facade.package-prerequisites\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcargo-process\t-\tcloth@4,graph@5,light2d@2,particles2d@8,particles3d@9,terrain@3,tilemap@1,timeline@7,video@6",
        "rust_facade.feature\t76\tRust facade consumption\tEvery facade module exposes an existing engine API\trust-facade-surface-001\trust.facade.complete-surface\trequired\tstructural-inspection\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcargo-process\t-\tordinary",
        "rust_facade.feature\t90\tRust facade consumption\tOne facade-only application runs 2D and 3D physics independently\trust-facade-dual-dimension-001\trust.facade.dual-dimension-runtime\trequired\tmetamorphic\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcargo-process\t-\tordinary",
    ];
    let mut actual = metadata.iter().map(metadata_record).collect::<Vec<_>>();
    actual.sort();
    let mut expected = expected.map(str::to_owned).to_vec();
    expected.sort();
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "checked-in acceptance metadata differs from closed-schema lock: \
             expected={expected:?}, actual={actual:?}"
        ))
    }
}

fn metadata_record(metadata: &ScenarioMetadata) -> String {
    let criticality = match metadata.criticality {
        RequirementCriticality::Advisory => "advisory",
        RequirementCriticality::Required => "required",
        RequirementCriticality::Critical => "critical",
    };
    let independence = match metadata.oracle_independence {
        OracleIndependence::ImplementationCoupled => "implementation-coupled",
        OracleIndependence::IndependentlyDerived => "independently-derived",
        OracleIndependence::ExternalAuthority => "external-authority",
        OracleIndependence::IndependentHumanJudgment => "independent-human-judgment",
    };
    let randomness = match metadata.randomness {
        RandomnessControl::None => "none".to_owned(),
        RandomnessControl::Seed(seed) => format!("seed:{seed}"),
    };
    let adapters = metadata
        .adapters
        .iter()
        .map(|value| value.as_str())
        .collect::<Vec<_>>()
        .join(",");
    let capabilities = if metadata.capabilities.is_empty() {
        "-".to_owned()
    } else {
        metadata
            .capabilities
            .iter()
            .map(|value| value.as_str())
            .collect::<Vec<_>>()
            .join(",")
    };
    let mut cases = metadata
        .cases
        .iter()
        .map(|case| format!("{}@{}", case.case_id(), case.row_ordinal()))
        .collect::<Vec<_>>();
    cases.sort();
    let cases = if cases.is_empty() {
        "ordinary".to_owned()
    } else {
        cases.join(",")
    };
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        metadata
            .source_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap(),
        metadata.source_line,
        metadata.feature,
        metadata.scenario,
        metadata.scenario_id,
        metadata.requirement_id,
        criticality,
        metadata.oracle_class.as_str(),
        independence,
        metadata.automation.as_str(),
        metadata.clock.evidence_field(),
        randomness,
        metadata.environment.as_str(),
        metadata.platform_target.map_or("-", PlatformTarget::as_str),
        adapters,
        capabilities,
        cases,
    )
}

pub(super) fn outline_metadata_record(gap_before_table: &str, rows: &str) -> String {
    let source = format!(
        "Feature: Outline lock\n\n  @scenario:runtime-ui-semantic-hit-testing-001 \
         @requirement:runtime.ui.semantic-hit-testing @criticality:required \
         @oracle:reference-model @independence:independently-derived @automation:automated \
         @clock:none @randomness:none @environment:headless @adapter:semantic-ui\n  \
         Scenario Outline: Case lock\n    Given a prepared body\n    When gravity is <force>\n    \
         Then the state is observed\n\n    Examples:\n{gap_before_table}      \
         | case_id | force |\n{rows}"
    );
    let mut feature = Feature::parse(source, GherkinEnv::default()).unwrap();
    feature.path = Some(PathBuf::from("outline-lock.feature"));
    let metadata = validate_feature_metadata(&[feature]).unwrap();
    metadata_record(&metadata[0])
}
