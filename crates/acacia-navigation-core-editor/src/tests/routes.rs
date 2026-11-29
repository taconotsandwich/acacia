use super::api;
use acacia_editor_protocol::{
    EditorHostValue,
    agentic::route_descriptor,
    routes::{RouteKind, RouteRequirement, route_spec},
};

#[test]
fn navigation_bake_describes_the_real_package_alternatives() {
    crate::initialize_editor_registry();
    let spec = route_spec(api::AUTHORING_NAVIGATION_BAKE).unwrap();
    let [
        RouteRequirement::RuntimeBackend,
        RouteRequirement::AnyEnginePackage(packages),
    ] = spec.requirements
    else {
        panic!("navigation bake must require a backend with either navigation package");
    };
    assert_eq!(*packages, ["acacia-navigation2d", "acacia-navigation3d"]);

    let EditorHostValue::Object(descriptor) = spec.descriptor() else {
        panic!("a route descriptor must be an object");
    };
    let Some(EditorHostValue::List(requirements)) = descriptor.get("requirements") else {
        panic!("a route descriptor must list its requirements");
    };
    let [
        EditorHostValue::String(runtime),
        EditorHostValue::Object(requirement),
    ] = requirements.as_slice()
    else {
        panic!("navigation requirements must describe the backend and package alternatives");
    };
    assert_eq!(runtime, "runtime-backend");
    let Some(EditorHostValue::List(packages)) = requirement.get("anyEnginePackage") else {
        panic!("any-package requirement must identify its package alternatives");
    };
    assert_eq!(
        packages,
        &vec!["acacia-navigation2d".into(), "acacia-navigation3d".into()]
    );
}

#[test]
fn navigation_bake_answers_like_every_job_route() {
    crate::initialize_editor_registry();
    let spec = route_spec(api::AUTHORING_NAVIGATION_BAKE).unwrap();
    assert_eq!(spec.kind, RouteKind::Job);
    assert!(
        spec.result
            .starts_with("object { jobId: u64 | null, message: string"),
        "{}",
        spec.result
    );

    let bake = route_descriptor(spec);
    assert_eq!(
        bake.input_schema["properties"]["indices"]["items"]["type"],
        "integer"
    );
    assert_eq!(
        bake.output_schema["properties"]["jobId"]["anyOf"][0]["type"],
        "integer"
    );
}
