//! Writes `dotnet/Acacia/Editor/EditorRoutes.g.cs` from every route the
//! editor CLI's linked package editors register, or with `--check` compares it
//! with the committed file and exits nonzero when it drifted.

#[path = "../package_editors.rs"]
mod package_editors;

use acacia_bindgen::emit_editor_routes;
use acacia_editor_protocol::routes::route_ids;

const EDITOR_ROUTES: &str = "dotnet/Acacia/Editor/EditorRoutes.g.cs";
const REGENERATE: &str = "cargo run -p acacia-editor-cli --bin acacia-editor-routes --locked";

fn main() {
    let mut registry = acacia_editor_protocol::EditorRegistry::default();
    package_editors::register(&mut registry);
    acacia_editor_protocol::install_editor_registry(registry);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let expected = emit_editor_routes::emit(route_ids());
    match args.as_slice() {
        [] => write(&expected),
        [flag] if flag == "--check" => check(&expected),
        _ => fail(&format!(
            "takes no argument or --check; received {}",
            args.join(" ")
        )),
    }
}

fn write(expected: &str) {
    if let Err(error) = std::fs::write(EDITOR_ROUTES, expected) {
        fail(&format!("write {EDITOR_ROUTES}: {error}"));
    }
    eprintln!("Wrote {EDITOR_ROUTES}");
}

fn check(expected: &str) {
    match std::fs::read_to_string(EDITOR_ROUTES) {
        Ok(committed) if committed == expected => println!("{EDITOR_ROUTES} is current"),
        Ok(_) => fail(&format!(
            "generated binding drift detected: {EDITOR_ROUTES} (content differs); regenerate it with {REGENERATE}"
        )),
        Err(error) => fail(&format!("read {EDITOR_ROUTES}: {error}")),
    }
}

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1)
}
