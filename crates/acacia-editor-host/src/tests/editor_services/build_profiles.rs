use super::*;
use acacia_editor_protocol::build::{BuildConfiguration, BuildProfile, BuildProfileId, BuildTarget};
use serde_json::json;

fn resolve(selection: BuildSelection) -> Result<PlayerBuild, String> {
    resolve_build(BuildRequest {
        selection,
        options: BuildOptions::default(),
    })
}

#[test]
fn supplied_profiles_preserve_all_three_aot_choices() {
    let label = acacia_engine_packages::platform_build_target("linux").unwrap().label;
    let platform = BuildProfile::platform(
        BuildTarget::Linux,
        acacia_editor_protocol::build::BuildConfiguration::Release,
        acacia_asset::RuntimeRole::Client,
        label.into(),
    );
    for choice in [json!(false), json!(true), json!(null)] {
        let mut value = serde_json::to_value(&platform).unwrap();
        value["aot"] = choice.clone();
        let profile = serde_json::from_value(value).unwrap();
        let build = resolve(BuildSelection::Profile(profile)).unwrap();
        assert_eq!(serde_json::to_value(build.aot).unwrap(), choice);
    }
}

#[test]
fn a_server_profile_id_selects_the_server_player() {
    let build = resolve(BuildSelection::Id(BuildProfileId("linux-release-server".into()))).unwrap();
    assert_eq!(build.role, acacia_asset::RuntimeRole::Server);
    assert_eq!(build.profile, "release");
    assert_eq!(build.profile_id(), BuildProfileId("linux-release-server".into()));
    let build = resolve(BuildSelection::Id(BuildProfileId("linux-release".into()))).unwrap();
    assert_eq!(build.role, acacia_asset::RuntimeRole::Client);
    assert_eq!(build.profile_id(), BuildProfileId("linux-release".into()));
}

#[test]
fn every_platform_target_s_build_reports_the_profile_it_is_of() {
    for target in acacia_engine_packages::PLATFORM_BUILD_TARGETS {
        for profile in ["dev", "release"] {
            let id = BuildProfileId(format!("{}-{profile}", target.token));
            assert_eq!(PlayerBuild::new(target, profile).profile_id(), id);
            assert_eq!(resolve(BuildSelection::Id(id.clone())).unwrap().profile_id(), id);
        }
    }
}

#[test]
fn a_supplied_profile_keeps_its_platform_s_name_and_no_build_is_clean() {
    let target = acacia_engine_packages::platform_build_target("linux").unwrap();
    let profile = BuildProfile {
        output_path: "artifacts/player".into(),
        ..BuildProfile::platform(
            BuildTarget::Linux,
            BuildConfiguration::Debug,
            acacia_asset::RuntimeRole::Client,
            target.label.into(),
        )
    };
    let expected = PlayerBuild {
        output_path: Some("artifacts/player".into()),
        ..PlayerBuild::new(target, "dev")
    };
    assert_eq!(resolve(BuildSelection::Profile(profile.clone())), Ok(expected));
    let renamed = BuildProfile {
        name: "Renamed".into(),
        ..profile
    };
    assert_eq!(
        resolve(BuildSelection::Profile(renamed)),
        Err(RouteArgumentError::BuildProfileOverride.to_string())
    );
    let clean = BuildRequest {
        selection: BuildSelection::Id(BuildProfileId("linux-dev".into())),
        options: BuildOptions {
            clean: true,
            ..Default::default()
        },
    };
    assert_eq!(
        resolve_build(clean),
        Err(RouteArgumentError::CleanBuildUnsupported.to_string())
    );
}
