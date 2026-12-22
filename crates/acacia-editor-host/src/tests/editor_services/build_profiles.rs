use super::*;
use acacia_editor_protocol::build::BuildProfileId;
use serde_json::json;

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
        let build = resolve_profile(BuildSelection::Profile(profile)).unwrap();
        assert_eq!(serde_json::to_value(build.aot).unwrap(), choice);
    }
}

#[test]
fn a_server_profile_id_selects_the_server_player() {
    let build = resolve_profile(BuildSelection::Id(BuildProfileId("linux-release-server".into()))).unwrap();
    assert_eq!(build.role, acacia_asset::RuntimeRole::Server);
    assert_eq!(build.profile, "release");
    assert_eq!(build.profile_id(), BuildProfileId("linux-release-server".into()));
    let build = resolve_profile(BuildSelection::Id(BuildProfileId("linux-release".into()))).unwrap();
    assert_eq!(build.role, acacia_asset::RuntimeRole::Client);
    assert_eq!(build.profile_id(), BuildProfileId("linux-release".into()));
}

#[test]
fn every_platform_target_s_build_reports_the_profile_it_is_of() {
    for target in acacia_engine_packages::PLATFORM_BUILD_TARGETS {
        for profile in ["dev", "release"] {
            let id = BuildProfileId(format!("{}-{profile}", target.token));
            assert_eq!(PlayerBuild::new(target, profile).profile_id(), id);
            assert_eq!(
                resolve_profile(BuildSelection::Id(id.clone())).unwrap().profile_id(),
                id
            );
        }
    }
}
