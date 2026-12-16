use acacia_app::{App, AppExit, MinimalPlugins};
use acacia_ecs::Resource;
use acacia_script_fields::PendingScriptFields;
use acacia_script_host::{
    callbacks::Update, ctx::ScriptCtx, registry::NativeDataRegistry, registry::NativeScriptRegistry,
    registry::register_native_records,
};

use crate::rust_scripts::{NativeScriptHost, NativeScriptHostError, wiring};

struct EditorService(usize);
impl Resource for EditorService {}

#[derive(Clone, Default)]
struct ServiceClient;

impl Update for ServiceClient {
    fn update(&mut self, cx: &mut ScriptCtx<'_>) {
        cx.resource_mut::<EditorService>().unwrap().0 += 1;
        cx.resource::<AppExit>().unwrap().request_with_code(17);
    }
}

fn wire(app: &mut App) -> Result<(), NativeScriptHostError> {
    use acacia_script_host::{export::deserialize_thunk, export::make_record, export::update_thunk};
    let mut callbacks = [None; 11];
    callbacks[3] = Some(update_thunk::<ServiceClient> as acacia_script_host::registry::records::CallbackThunk);
    let record = make_record::<ServiceClient>(
        "application::ServiceClient",
        deserialize_thunk::<ServiceClient>,
        callbacks,
        [&[], &[], &["AppExit"], &["EditorService"], &[]],
        &[],
    );
    let mut scripts = NativeScriptRegistry::new();
    let mut data = NativeDataRegistry::new();
    register_native_records(&mut scripts, &mut data, &[record], &[], None).unwrap();
    wiring::install_registries(app, scripts, data)
}

#[test]
fn authored_script_can_use_application_services_and_standard_resources() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_resource(EditorService(9));
    NativeScriptHost::expose_resource::<EditorService>(&mut app).unwrap();
    wire(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    super::author(&mut app, "application::ServiceClient", &[]);
    NativeScriptHost::attach_authored(&mut app).unwrap();
    app.run_once();
    assert_eq!(app.world.resource::<EditorService>().0, 10);
    assert_eq!(app.world.resource::<AppExit>().exit_code(), Some(17));
}

#[test]
fn exposure_is_local_to_the_app_and_cannot_change_after_wiring() {
    let mut exposed = App::new();
    NativeScriptHost::expose_resource::<EditorService>(&mut exposed).unwrap();
    wire(&mut exposed).unwrap();
    assert!(NativeScriptHost::expose_resource::<EditorService>(&mut exposed).is_err());

    let mut other = App::new();
    other.add_resource(EditorService(1));
    let error = wire(&mut other).unwrap_err();
    assert!(
        matches!(
            error,
            NativeScriptHostError::AccessResolution(acacia_script_host::access::AccessResolveError::UnknownResource {
                ref script,
                axis: acacia_script_host::access::AccessAxis::ResourceWrite,
                ref name,
            }) if script == "application::ServiceClient" && name == "EditorService"
        ),
        "{error}"
    );
}

#[test]
fn application_cannot_replace_an_engine_resource_with_another_type() {
    struct AppExit;
    impl Resource for AppExit {}
    let mut app = App::new();
    let error = NativeScriptHost::expose_resource::<AppExit>(&mut app).unwrap_err();
    assert!(
        matches!(error, NativeScriptHostError::ResourceTypeConflict { name: "AppExit" }),
        "{error}"
    );
}
