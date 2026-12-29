//! Writes `dotnet/Acacia/Editor/RouteIds.g.cs` and
//! `dotnet/Acacia/Editor/EditorHostErrorKind.g.cs` from the protocol and every
//! route the editor CLI's linked package editors register, or with `--check`
//! compares them with the committed files and exits nonzero when either drifted.

#![forbid(unsafe_code)]

#[path = "../package_editors.rs"]
mod package_editors;

use acacia_bindgen::emit_editor_routes;
use acacia_editor_protocol::routes::route_gates;

const EDITOR_ROUTES: &str = "dotnet/Acacia/Editor/RouteIds.g.cs";
const EDITOR_ERROR_KINDS: &str = "dotnet/Acacia/Editor/EditorHostErrorKind.g.cs";
const REGENERATE: &str = "cargo run -p acacia-editor-cli --bin acacia-editor-routes --locked";

fn main() {
    acacia_editor_protocol::ensure_editor_registry_with(package_editors::register);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outputs = [
        (EDITOR_ROUTES, emit_editor_routes::emit(route_gates())),
        (EDITOR_ERROR_KINDS, emit_editor_routes::emit_error_kinds()),
    ];
    match args.as_slice() {
        [] => {
            for (path, expected) in &outputs {
                write(path, expected);
            }
        }
        [flag] if flag == "--check" => {
            for (path, expected) in &outputs {
                check(path, expected);
            }
        }
        _ => fail(&format!("takes no argument or --check; received {}", args.join(" "))),
    }
}

fn write(path: &str, expected: &str) {
    if let Err(error) = std::fs::write(path, expected) {
        fail(&format!("write {path}: {error}"));
    }
    eprintln!("Wrote {path}");
}

fn check(path: &str, expected: &str) {
    match std::fs::read_to_string(path) {
        Ok(committed) if committed == expected => println!("{path} is current"),
        Ok(_) => fail(&format!(
            "generated binding drift detected: {path} (content differs); regenerate it with {REGENERATE}"
        )),
        Err(error) => fail(&format!("read {path}: {error}")),
    }
}

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1)
}
