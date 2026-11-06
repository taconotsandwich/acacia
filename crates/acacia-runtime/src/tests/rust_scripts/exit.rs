use acacia_app::{AppExit, MinimalPlugins};
use acacia_script_rs::{ScriptCtx, Update, script};
use acacia_scripting_core::PendingScriptFields;
use acacia_scripting_core::field_tlv::AuthoredValue;

use super::{author, fixture_app, run_native_boot_attach, wire_native_rust_scripts};

#[script(access(resource_read(AppExit)))]
#[derive(Clone, Default)]
struct ExitRequester {
    #[field]
    code: i32,
}

impl Update for ExitRequester {
    fn update(&mut self, ctx: &mut ScriptCtx) {
        ctx.resource::<AppExit>()
            .expect("the standard host must expose its exit resource")
            .request_with_code(self.code);
    }
}

#[test]
fn declared_script_can_request_the_standard_host_to_exit() {
    let mut app = fixture_app();
    app.add_plugins(MinimalPlugins);
    let exit = app.world.resource::<AppExit>().clone();
    assert_eq!(exit.exit_code(), None);

    wire_native_rust_scripts(&mut app).expect("AppExit declared access should resolve");
    PendingScriptFields::register(&mut app.world);
    author(
        &mut app,
        "acacia_runtime::ExitRequester",
        &[("code".to_owned(), AuthoredValue::Integer(23))],
    );
    run_native_boot_attach(&mut app).expect("the exit-requesting script should attach");

    app.run_once();

    assert_eq!(exit.exit_code(), Some(23));
}
