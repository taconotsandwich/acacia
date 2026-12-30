use super::*;
use crate::{
    EditorHostRequest,
    routes::{LiveArguments, RouteArgumentError, route_spec, validate_live_arguments},
};
use acacia_asset::RuntimeRole;
use serde_json::json;

fn request(arguments: serde_json::Value) -> EditorHostRequest {
    EditorHostRequest {
        target: None,
        api: crate::routes::api::PROJECT_BUILD.into(),
        arguments: serde_json::from_value(arguments).unwrap(),
    }
}

fn resolve_live_arguments(request: &EditorHostRequest) -> Result<LiveArguments, RouteArgumentError> {
    validate_live_arguments(route_spec(&request.api).unwrap(), &request.arguments)
}

#[test]
fn build_route_accepts_pipeline_and_direct_requests_and_rejects_ambiguous_ones() {
    crate::initialize_editor_registry();
    let id = request(json!({"id": "linux-dev", "options": null}));
    let LiveArguments::BuildPlayer(PlayerBuildCall::Pipeline(parsed)) = resolve_live_arguments(&id).unwrap() else {
        panic!("build is not a pipeline request");
    };
    assert_eq!(parsed.selection, BuildSelection::Id(BuildProfileId("linux-dev".into())));
    assert_eq!(parsed.options, BuildOptions::default());
    let profile = BuildProfile::platform(
        BuildTarget::MacOS,
        BuildConfiguration::Release,
        RuntimeRole::Server,
        "macOS".into(),
    );
    let value = serde_json::to_value(&profile).unwrap();
    assert_eq!(value["target"], "MacOS");
    assert_eq!(value["configuration"], "Release");
    assert_eq!(value["role"], "server");
    assert_eq!(profile.id, BuildProfileId("macos-release-server".into()));
    let full = request(json!({"profile": value, "options": {"runAfterBuild": true}}));
    let LiveArguments::BuildPlayer(PlayerBuildCall::Pipeline(parsed)) = resolve_live_arguments(&full).unwrap() else {
        panic!("build is not a pipeline request");
    };
    assert_eq!(parsed.selection, BuildSelection::Profile(profile));
    assert!(parsed.options.run_after_build);
    assert!(parsed.options.wait_for_completion);
    let LiveArguments::BuildPlayer(PlayerBuildCall::Direct(empty)) =
        resolve_live_arguments(&request(json!({}))).unwrap()
    else {
        panic!("empty build request must parse as direct");
    };
    assert_eq!(empty, DirectBuildRequest::default());
    let direct = request(json!({
        "target": "web",
        "profile": "release",
        "role": "server",
        "outputPath": "artifacts/player",
        "startupNodeAsset": "assets/start.acacia",
        "aot": true,
    }));
    let LiveArguments::BuildPlayer(PlayerBuildCall::Direct(parsed)) = resolve_live_arguments(&direct).unwrap() else {
        panic!("direct build request must parse as direct");
    };
    assert_eq!(parsed.target.as_deref(), Some("web"));
    assert_eq!(parsed.profile.as_deref(), Some("release"));
    assert_eq!(parsed.role, Some(RuntimeRole::Server));
    assert_eq!(parsed.output_path.as_deref(), Some("artifacts/player"));
    assert_eq!(parsed.startup_node_asset.as_deref(), Some("assets/start.acacia"));
    assert_eq!(parsed.aot, Some(true));
    for value in [
        json!({"id": ""}),
        json!({"id": 3}),
        json!({"id": null}),
        json!({"id": "linux-dev", "profile": {}}),
        json!({"id": "linux-dev", "options": {"unknown": true}}),
        json!({"id": "linux-dev", "target": "web"}),
        json!({"options": {}}),
        json!({"profile": 3}),
        json!({"target": 3}),
        json!({"aot": "yes"}),
        json!({"role": "referee"}),
        json!({"sizeReference": -1}),
        json!({"id": "linux-dev", "host": "std"}),
        json!({"id": "linux-dev", "sizeReport": false}),
    ] {
        assert!(resolve_live_arguments(&request(value.clone())).is_err(), "{value}");
    }
}

#[test]
fn a_direct_build_takes_every_argument_of_the_build_command() {
    crate::initialize_editor_registry();
    let arguments = json!({
        "target": "linux",
        "host": "std",
        "managedMode": "coreclr",
        "sizeReport": false,
        "sizeReference": 1024,
        "importCacheRetry": "off",
    });
    let LiveArguments::BuildPlayer(PlayerBuildCall::Direct(parsed)) =
        resolve_live_arguments(&request(arguments.clone())).unwrap()
    else {
        panic!("a build by its parts must parse as direct");
    };
    assert_eq!(
        parsed,
        DirectBuildRequest {
            target: Some("linux".into()),
            host: Some("std".into()),
            managed_mode: Some("coreclr".into()),
            size_report: Some(false),
            size_reference: Some(1024),
            import_cache_retry: Some("off".into()),
            ..DirectBuildRequest::default()
        }
    );
    assert_eq!(serde_json::to_value(parsed).unwrap(), arguments);
    let LiveArguments::BuildPlayer(call) =
        resolve_live_arguments(&request(json!({"id": "linux-dev", "host": null}))).unwrap()
    else {
        panic!("the build route parses as a build");
    };
    assert!(matches!(call, PlayerBuildCall::Pipeline(_)));
}

#[test]
fn a_selected_build_names_the_parts_a_direct_build_takes() {
    let server = BuildSelection::Id(BuildProfileId("web-release-server".into()));
    assert_eq!(
        server.direct().unwrap(),
        DirectBuildRequest {
            target: Some("web".into()),
            profile: Some("release".into()),
            role: Some(RuntimeRole::Server),
            ..DirectBuildRequest::default()
        }
    );
    let platform = BuildProfile::platform(
        BuildTarget::Linux,
        BuildConfiguration::Debug,
        RuntimeRole::Client,
        "Linux".into(),
    );
    let overridden = BuildProfile {
        output_path: "artifacts/player".into(),
        startup_node_asset: "assets/start.acacia".into(),
        aot: Some(false),
        ..platform.clone()
    };
    let parts = DirectBuildRequest {
        target: Some("linux".into()),
        profile: Some("dev".into()),
        role: Some(RuntimeRole::Client),
        ..DirectBuildRequest::default()
    };
    assert_eq!(BuildSelection::Profile(platform.clone()).direct().unwrap(), parts);
    assert_eq!(
        BuildSelection::Profile(overridden).direct().unwrap(),
        DirectBuildRequest {
            output_path: Some("artifacts/player".into()),
            startup_node_asset: Some("assets/start.acacia".into()),
            aot: Some(false),
            ..parts
        }
    );
}

#[test]
fn a_build_that_runs_its_player_takes_no_parts_and_no_build_is_clean() {
    let request = |selection, clean, run_after_build| BuildRequest {
        selection,
        options: BuildOptions {
            clean,
            run_after_build,
            ..BuildOptions::default()
        },
    };
    let id = || BuildSelection::Id(BuildProfileId("linux-dev".into()));
    let overridden = || {
        BuildSelection::Profile(BuildProfile {
            aot: Some(false),
            ..BuildProfile::platform(
                BuildTarget::Linux,
                BuildConfiguration::Debug,
                RuntimeRole::Client,
                "Linux".into(),
            )
        })
    };
    assert_eq!(request(id(), false, true).direct().unwrap(), id().direct().unwrap());
    assert_eq!(request(overridden(), false, false).direct().unwrap().aot, Some(false));
    assert!(matches!(
        request(overridden(), false, true).direct(),
        Err(RouteArgumentError::RunOverridesBuildProfile)
    ));
    assert!(matches!(
        request(id(), true, false).direct(),
        Err(RouteArgumentError::CleanBuildUnsupported)
    ));
}

#[test]
fn a_selected_build_of_another_name_or_shape_is_refused() {
    for id in ["linux", "linux-fast", "linux-dev-client"] {
        assert!(
            matches!(
                BuildSelection::Id(BuildProfileId(id.into())).direct(),
                Err(RouteArgumentError::InvalidBuildProfileId)
            ),
            "{id}"
        );
    }
    let platform = BuildProfile::platform(
        BuildTarget::Linux,
        BuildConfiguration::Debug,
        RuntimeRole::Client,
        "Linux".into(),
    );
    let foreign = BuildProfile {
        id: BuildProfileId("web-dev".into()),
        ..platform
    };
    assert!(matches!(
        BuildSelection::Profile(foreign).direct(),
        Err(RouteArgumentError::BuildProfileOverride)
    ));
}

#[test]
fn a_bake_of_the_open_world_takes_a_profile() {
    crate::initialize_editor_registry();
    let route = EditorHostRequest {
        target: None,
        api: crate::routes::api::PROJECT_LIGHTING_BAKE.into(),
        arguments: serde_json::from_value(json!({"scene": null, "profile": "fast.acaciadata"})).unwrap(),
    };
    assert!(matches!(
        resolve_live_arguments(&route).unwrap(),
        LiveArguments::LightingBake(crate::routes::LightingBakeAction::Scene { profile: Some(profile) })
            if profile == "fast.acaciadata"
    ));
}

#[test]
fn build_report_uses_the_managed_millisecond_wire_contract() {
    crate::initialize_editor_registry();
    let report = BuildReport {
        profile: BuildProfileId("linux-dev".into()),
        result: BuildResultKind::Succeeded,
        output_path: String::new(),
        executable_path: Some("build/MyGame/MyGame".into()),
        duration: Duration::from_millis(1250),
        warnings: vec![],
        errors: vec![],
        stages: vec![BuildStageTiming {
            stage: "compile_runtime".into(),
            component: "runtime".into(),
            action: "compile engine runtime".into(),
            duration: Duration::from_micros(950_500),
        }],
        bundle_size: Some(BundleSizeSummary {
            root: "build/MyGame".into(),
            exe_bytes: 4096,
            static_lib_bytes: Some(256),
            scripts_bytes: 2048,
            data_bytes: 1024,
            groups: vec![BundleSizeGroup {
                name: "groups/default.group".into(),
                bytes: 512,
            }],
            other_bytes: 128,
            total_bytes: 7552,
        }),
    };
    let value = serde_json::to_value(&report).unwrap();
    assert_eq!(value["profile"], "linux-dev");
    assert_eq!(value["result"], "Succeeded");
    assert_eq!(value["durationMs"], 1250.0);
    assert_eq!(value["executablePath"], "build/MyGame/MyGame");
    assert_eq!(value["stages"][0]["durationMs"], 950.5);
    assert_eq!(value["bundleSize"]["staticLibBytes"], 256);
    assert!(value["bundleSize"].get("staticlibBytes").is_none());
    assert_eq!(serde_json::from_value::<BuildReport>(value.clone()).unwrap(), report);
    for bad in [json!(-1), json!("00:00:01")] {
        let mut invalid = value.clone();
        invalid["durationMs"] = bad.clone();
        assert!(serde_json::from_value::<BuildReport>(invalid).is_err());
        let mut invalid_stage = value.clone();
        invalid_stage["stages"][0]["durationMs"] = bad;
        assert!(serde_json::from_value::<BuildReport>(invalid_stage).is_err());
    }
    let legacy = json!({
        "profile": "linux-dev",
        "result": "Succeeded",
        "outputPath": "",
        "durationMs": 250.0,
        "warnings": [],
        "errors": []
    });
    let decoded: BuildReport = serde_json::from_value(legacy).unwrap();
    assert!(decoded.stages.is_empty());
    assert!(decoded.executable_path.is_none());
    assert!(decoded.bundle_size.is_none());
}

#[test]
fn build_profiles_preserve_all_three_aot_choices() {
    crate::initialize_editor_registry();
    let profile = BuildProfile::platform(
        BuildTarget::Linux,
        BuildConfiguration::Release,
        RuntimeRole::Client,
        "Linux".into(),
    );
    for choice in [json!(false), json!(true), json!(null)] {
        let mut value = serde_json::to_value(&profile).unwrap();
        value["aot"] = choice.clone();
        let profile: BuildProfile = serde_json::from_value(value).unwrap();
        assert_eq!(serde_json::to_value(profile).unwrap()["aot"], choice);
    }
}

#[test]
fn each_build_configuration_names_its_cargo_profile() {
    assert_eq!(BuildConfiguration::Debug.profile(), "dev");
    assert_eq!(BuildConfiguration::Release.profile(), "release");
}

#[test]
fn build_target_tokens_round_trip() {
    for (target, token) in [
        (BuildTarget::Windows, "windows"),
        (BuildTarget::MacOS, "macos"),
        (BuildTarget::Linux, "linux"),
        (BuildTarget::SteamOS, "steamos"),
        (BuildTarget::Fedora, "fedora"),
        (BuildTarget::Ubuntu, "ubuntu"),
        (BuildTarget::Web, "web"),
        (BuildTarget::Ios, "ios"),
        (BuildTarget::Android, "android"),
        (BuildTarget::IosSimulator, "ios-sim"),
        (BuildTarget::Bare, "bare"),
    ] {
        assert_eq!(target.token(), token);
        assert_eq!(BuildTarget::from_token(token), Some(target));
    }
    assert_eq!(BuildTarget::from_token("unknown"), None);
}

#[test]
fn build_result_kind_wire_names_round_trip() {
    for (kind, wire) in [
        (BuildResultKind::Succeeded, "succeeded"),
        (BuildResultKind::Failed, "failed"),
        (BuildResultKind::Cancelled, "cancelled"),
    ] {
        assert_eq!(kind.as_str(), wire);
        assert_eq!(BuildResultKind::from_wire(wire), Some(kind));
    }
    assert_eq!(BuildResultKind::from_wire("unknown"), None);
}

#[test]
fn build_profile_ids_name_the_target_configuration_and_server_role() {
    assert_eq!(
        BuildProfileId::new(
            BuildTarget::IosSimulator,
            BuildConfiguration::Debug,
            RuntimeRole::Client
        )
        .0,
        "ios-sim-dev"
    );
    assert_eq!(
        BuildProfileId::new(BuildTarget::Linux, BuildConfiguration::Release, RuntimeRole::Server).0,
        "linux-release-server"
    );
}

#[test]
fn a_build_profile_id_reads_back_the_parts_it_was_made_of() {
    for target in [BuildTarget::Linux, BuildTarget::IosSimulator] {
        for configuration in [BuildConfiguration::Debug, BuildConfiguration::Release] {
            for role in [RuntimeRole::Client, RuntimeRole::Server] {
                assert_eq!(
                    build_profile_parts(&BuildProfileId::new(target, configuration, role)),
                    Some((target.token(), configuration, role))
                );
            }
        }
    }
    for id in [
        "",
        "linux",
        "linux-server",
        "linuxdev",
        "linux-fast",
        "linux-dev-client",
    ] {
        assert_eq!(build_profile_parts(&BuildProfileId(id.into())), None, "{id}");
    }
}

#[test]
fn build_profile_without_a_role_is_a_client_profile() {
    crate::initialize_editor_registry();
    let profile = BuildProfile::platform(
        BuildTarget::Linux,
        BuildConfiguration::Debug,
        RuntimeRole::Client,
        "Linux".into(),
    );
    let mut value = serde_json::to_value(&profile).unwrap();
    value.as_object_mut().unwrap().remove("role");
    assert_eq!(serde_json::from_value::<BuildProfile>(value).unwrap(), profile);
}

#[test]
fn a_bake_report_is_the_object_the_route_names() {
    crate::initialize_editor_registry();
    let report = LightingBakeReport {
        message: "Baked 1 files.".into(),
        written: vec!["assets/hall.lighting-probes-1.acaciadata".into()],
        warnings: vec!["No lightmap target".into()],
    };
    let value = serde_json::Value::from(report);
    assert_eq!(
        value,
        json!({
            "message": "Baked 1 files.",
            "written": ["assets/hall.lighting-probes-1.acaciadata"],
            "warnings": ["No lightmap target"],
        })
    );
    let route = route_spec(crate::routes::api::PROJECT_LIGHTING_BAKE).unwrap();
    assert!(crate::routes::RouteType::parse(route.result).accepts(&crate::EditorHostValue::from_json(value)));
}
