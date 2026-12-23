use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

use acacia_editor_protocol::{
    build::{BuildConfiguration, BuildProfile, BuildTarget},
    jobs::{JobStatus, JobStore},
};
use serde_json::{Value, json};

use super::*;
use crate::{routes::RouteReply, tests::read_back};

fn project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = 'built'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    project
}

fn call(api: &str, project: &Path, arguments: Value) -> RouteReply {
    routes::run(api, Some(project), arguments, Arc::default(), None).unwrap()
}

/// The product folders of a project that has built three products.
fn products(project: &Path) -> [PathBuf; 3] {
    ["client/linux/dev", "client/web/release", "server/linux/dev"].map(|product| {
        let folder = project.join("builds").join(product);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    })
}

#[test]
fn a_clean_removes_what_its_id_or_its_selectors_name() {
    let project = project();
    let root = project.path();
    for (arguments, left) in [
        (json!({"id":"linux-dev"}), [false, true, true]),
        (json!({"id":"linux-dev-server"}), [true, true, false]),
        (json!({"role":"client"}), [false, false, true]),
        (json!({"target":"linux","profile":"dev"}), [false, true, false]),
        (json!({"id":null,"role":null}), [false, false, false]),
        (json!({"id":"macos-dev"}), [true, true, true]),
    ] {
        let products = products(root);
        let reply = call(api::PROJECT_CLEAN, root, arguments.clone());
        assert!(reply.error.is_none(), "{arguments}: {:?}", reply.error);
        assert_eq!(products.each_ref().map(|product| product.exists()), left, "{arguments}");
        let removed = reply.value.unwrap()["removed"].as_array().unwrap().clone();
        assert_eq!(removed.is_empty(), left == [true; 3], "{arguments}: {removed:?}");
        for path in removed {
            assert!(!Path::new(path.as_str().unwrap()).exists(), "{arguments}: {path}");
        }
    }
}

#[test]
fn a_clean_that_names_no_product_removes_nothing() {
    let project = project();
    let products = products(project.path());
    for (arguments, message) in [
        (json!({"id":"linux-dev","role":"client"}), "either a build profile id"),
        (json!({"id":"linux"}), "ends in -dev or -release"),
        (json!({"id":"plan9-dev"}), "unknown target platform 'plan9'"),
        (json!({"target":"plan9"}), "unknown target platform 'plan9'"),
        (json!({"profile":"fast"}), "unknown profile 'fast'"),
        (json!({"role":"editor"}), "unknown variant `editor`"),
    ] {
        let reply = call(api::PROJECT_CLEAN, project.path(), arguments.clone());
        let error = reply.error.unwrap().to_string();
        assert!(error.contains(message), "{arguments}: {error}");
        assert!(products.iter().all(|product| product.exists()), "{arguments}");
    }
}

#[test]
fn a_cancelled_clean_removes_nothing() {
    let project = project();
    let products = products(project.path());
    let cancelled = Arc::new(AtomicBool::new(true));
    let reply = routes::run(api::PROJECT_CLEAN, Some(project.path()), json!({}), cancelled, None).unwrap();
    assert!(matches!(reply.error, Some(CliError::Cancelled)));
    assert!(products.iter().all(|product| product.exists()));
}

#[test]
fn a_failed_build_reports_what_it_was_and_why_it_failed() {
    let project = project();
    let reply = call(
        api::PROJECT_BUILD,
        project.path(),
        json!({"target":"web","profile":"release","host":"missing"}),
    );
    let value = reply.value.unwrap();
    let error = reply.error.unwrap().to_string();
    assert!(error.contains("unknown host profile 'missing'"), "{error}");
    assert_eq!(value["profile"], "web-release");
    assert_eq!(value["result"], "Failed");
    assert_eq!(value["errors"], json!([error]));
    let job = JobStore::read(project.path(), reply.job_id.unwrap().as_str()).unwrap();
    assert_eq!(job.status, JobStatus::Failed);
    assert_eq!(
        job.result.unwrap(),
        json!({"value":read_back(&value),"error":{"code":"failed","message":error}})
    );
}

#[test]
fn a_build_of_a_profile_builds_what_its_id_or_its_parts_name() {
    let project = project();
    // A manifest without engine packages ends the build before it runs a tool.
    std::fs::write(project.path().join("acacia.toml"), "[project]\nname = 'built'\n").unwrap();
    let profile = BuildProfile::platform(
        BuildTarget::Web,
        BuildConfiguration::Release,
        RuntimeRole::Client,
        "Web".into(),
    );
    for arguments in [
        json!({"id":"web-release"}),
        #[cfg(feature = "run")]
        json!({"id":"web-release","options":{"runAfterBuild":true}}),
        json!({"profile":profile}),
        json!({"target":"web","profile":"release"}),
    ] {
        let reply = call(api::PROJECT_BUILD, project.path(), arguments.clone());
        assert_eq!(reply.value.unwrap()["profile"], "web-release", "{arguments}");
        let error = reply.error.unwrap().to_string();
        assert!(error.contains("[engine.packages]"), "{arguments}: {error}");
    }
}

#[cfg(not(feature = "run"))]
#[test]
fn a_build_that_is_to_run_its_player_needs_the_run_feature() {
    let project = project();
    let arguments = json!({"id":"web-release","options":{"runAfterBuild":true}});
    let reply = call(api::PROJECT_BUILD, project.path(), arguments);
    assert!(reply.value.is_none());
    assert!(
        matches!(reply.error, Some(CliError::RunUnsupported)),
        "{:?}",
        reply.error
    );
}

#[test]
fn a_build_that_cannot_be_what_it_asks_for_is_refused() {
    let project = project();
    for (arguments, message) in [
        (json!({"id":"linux"}), "must end in -dev or -release"),
        (json!({"id":"plan9-dev"}), "unknown target platform 'plan9'"),
        (json!({"id":"linux-dev","target":"web"}), "either a pipeline request"),
        (json!({"options":{}}), "either a pipeline request"),
        (
            json!({"id":"linux-dev","options":{"clean":true}}),
            "Clean builds are not supported",
        ),
        (json!({"profile":{}}), "Invalid build profile"),
        (json!({"profile":"fast"}), "unknown profile 'fast'"),
        (json!({"target":"plan9"}), "unknown target platform 'plan9'"),
        (json!({"role":"editor"}), "unknown variant `editor`"),
        (json!({"managedMode":"jit"}), "jit"),
        (json!({"importCacheRetry":"always"}), "unknown variant `always`"),
    ] {
        let reply = call(api::PROJECT_BUILD, project.path(), arguments.clone());
        assert!(reply.value.is_none(), "{arguments}");
        let error = reply.error.unwrap().to_string();
        assert!(error.contains(message), "{arguments}: {error}");
    }
}

#[test]
fn build_and_clean_need_a_project() {
    for api in [api::PROJECT_BUILD, api::PROJECT_CLEAN] {
        let reply = routes::run(api, None, json!({}), Arc::default(), None).unwrap();
        assert!(matches!(reply.error, Some(CliError::ProjectRequired)), "{api}");
    }
}

#[test]
fn default_native_target_requires_the_host_architecture() {
    let os_target = TargetPlatform::detect_host();
    let resolved = default_native_target();
    if os_target.is_native_host() {
        assert_eq!(resolved.unwrap(), os_target);
    } else {
        let CliError::UnsupportedHostArchitecture {
            expected_arch,
            host_arch,
            ..
        } = resolved.unwrap_err()
        else {
            panic!("expected UnsupportedHostArchitecture");
        };
        assert_eq!(
            expected_arch,
            os_target
                .fixed_architecture()
                .expect("detected host platforms have a fixed architecture")
        );
        assert_eq!(host_arch, std::env::consts::ARCH);
    }
}
