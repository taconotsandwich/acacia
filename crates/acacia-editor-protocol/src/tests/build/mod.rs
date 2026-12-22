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
    assert_eq!(parsed.role.as_deref(), Some("server"));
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
    ] {
        assert!(resolve_live_arguments(&request(value.clone())).is_err(), "{value}");
    }
}

#[test]
fn the_editor_refuses_the_arguments_only_the_command_line_takes() {
    crate::initialize_editor_registry();
    let route = |api: &str, arguments: serde_json::Value| EditorHostRequest {
        target: None,
        api: api.into(),
        arguments: serde_json::from_value(arguments).unwrap(),
    };
    let build = crate::routes::api::PROJECT_BUILD;
    let clean = crate::routes::api::PROJECT_CLEAN;
    for (api, argument, value) in [
        (build, "host", json!("std")),
        (build, "managedMode", json!("coreclr")),
        (build, "sizeReport", json!(false)),
        (build, "sizeReference", json!(1024)),
        (build, "importCacheRetry", json!("off")),
        (clean, "role", json!("server")),
        (clean, "target", json!("linux")),
        (clean, "profile", json!("dev")),
    ] {
        let error = resolve_live_arguments(&route(api, json!({"id": "linux-dev", argument: value}))).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("Route '{api}' takes argument '{argument}' only on the command line.")
        );
        resolve_live_arguments(&route(api, json!({"id": "linux-dev", argument: null}))).unwrap();
    }
    for unnamed in [json!({}), json!({"id": null}), json!({"id": " "})] {
        let error = resolve_live_arguments(&route(clean, unnamed.clone())).unwrap_err();
        assert_eq!(
            error.to_string(),
            crate::routes::RouteArgumentError::InvalidBuildSelection.to_string(),
            "{unnamed}"
        );
    }
}

#[test]
fn the_editor_bakes_the_saved_world_and_refuses_a_scene() {
    crate::initialize_editor_registry();
    let bake = crate::routes::api::PROJECT_LIGHTING_BAKE;
    let route = |arguments: serde_json::Value| EditorHostRequest {
        target: None,
        api: bake.into(),
        arguments: serde_json::from_value(arguments).unwrap(),
    };
    let error = resolve_live_arguments(&route(json!({"scene": "scenes/room.acacia"}))).unwrap_err();
    assert_eq!(
        error.to_string(),
        format!("Route '{bake}' takes argument 'scene' only on the command line.")
    );
    assert!(matches!(
        resolve_live_arguments(&route(json!({"scene": null, "profile": "fast.acaciadata"}))).unwrap(),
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
            duration_ms: 950.5,
        }],
        bundle_size: Some(BundleSizeSummary {
            root: "build/MyGame".into(),
            exe_bytes: 4096,
            staticlib_bytes: None,
            scripts_bytes: 2048,
            data_bytes: 1024,
            groups: vec![BundleSizeGroup {
                name: "groups/default.group".into(),
                bytes: 512,
            }],
            other_bytes: 128,
            total_bytes: 7296,
        }),
    };
    let value = serde_json::to_value(&report).unwrap();
    assert_eq!(value["profile"], "linux-dev");
    assert_eq!(value["result"], "Succeeded");
    assert_eq!(value["durationMs"], 1250.0);
    assert_eq!(value["executablePath"], "build/MyGame/MyGame");
    assert_eq!(serde_json::from_value::<BuildReport>(value.clone()).unwrap(), report);
    for bad in [json!(-1), json!("00:00:01")] {
        let mut invalid = value.clone();
        invalid["durationMs"] = bad;
        assert!(serde_json::from_value::<BuildReport>(invalid).is_err());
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
fn clean_route_is_live_and_takes_exactly_one_profile_id() {
    crate::initialize_editor_registry();
    let clean = |arguments: serde_json::Value| EditorHostRequest {
        target: None,
        api: crate::routes::api::PROJECT_CLEAN.into(),
        arguments: serde_json::from_value(arguments).unwrap(),
    };
    let parsed = resolve_live_arguments(&clean(json!({"id": "linux-release-server"}))).unwrap();
    assert_eq!(
        parsed,
        LiveArguments::BuildPipelineClean(BuildProfileId("linux-release-server".into()))
    );
    for value in [json!({}), json!({"id": ""}), json!({"id": 3})] {
        assert!(resolve_live_arguments(&clean(value)).is_err());
    }
}
