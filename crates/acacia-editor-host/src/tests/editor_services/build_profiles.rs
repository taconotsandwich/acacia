use super::*;
use acacia_editor_protocol::build::BuildProfileId;
use serde_json::json;

#[test]
fn supplied_profiles_preserve_all_three_aot_choices() {
    let (_, platform) = resolve_profile(BuildSelection::Id(BuildProfileId("linux-release".into()))).unwrap();
    for choice in [json!(false), json!(true), json!(null)] {
        let mut value = serde_json::to_value(&platform).unwrap();
        value["aot"] = choice.clone();
        let profile = serde_json::from_value(value).unwrap();
        let (build, _) = resolve_profile(BuildSelection::Profile(profile)).unwrap();
        assert_eq!(serde_json::to_value(build.aot).unwrap(), choice);
    }
}

#[test]
fn a_server_profile_id_selects_the_server_player() {
    let (build, platform) = resolve_profile(BuildSelection::Id(BuildProfileId("linux-release-server".into()))).unwrap();
    assert_eq!(build.role, acacia_asset::RuntimeRole::Server);
    assert_eq!(build.profile, "release");
    assert_eq!(platform.id, BuildProfileId("linux-release-server".into()));
    let (build, platform) = resolve_profile(BuildSelection::Id(BuildProfileId("linux-release".into()))).unwrap();
    assert_eq!(build.role, acacia_asset::RuntimeRole::Client);
    assert_eq!(platform.id, BuildProfileId("linux-release".into()));
}
