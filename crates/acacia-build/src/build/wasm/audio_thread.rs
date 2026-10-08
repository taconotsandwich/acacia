use super::{CliError, Path};

pub(super) fn install(path: &Path) -> Result<(), CliError> {
    let source = std::fs::read_to_string(path)?;
    std::fs::write(path, with_thread_cleanup(source)?)?;
    Ok(())
}

fn with_thread_cleanup(mut source: String) -> Result<String, CliError> {
    // A managed pthread can reuse its JS worker. wasm-bindgen caches one
    // instance per module; destroying TLS alone leaves that freed instance
    // cached. Release its references so the next initSync allocates fresh TLS.
    let initialization = source
        .split_once("function __wbg_finalize_init(")
        .and_then(|(_, rest)| rest.split_once("wasmModule = module;"))
        .and_then(|(_, rest)| rest.split_once("wasm.__wbindgen_start("))
        .map(|(body, _)| body);
    let Some(initialization) = initialization.filter(|_| {
        source.contains("let wasmModule, wasmInstance, wasm;")
            && source.contains("if (wasm !== undefined) return wasm;")
    }) else {
        return Err(CliError::Other(
            "wasm-bindgen glue does not expose the expected audio thread lifecycle".into(),
        ));
    };
    let resets = initialization
        .lines()
        .map(str::trim)
        .filter(|line| {
            line.strip_suffix(" = null;").is_some_and(|name| {
                name.starts_with("cached")
                    && name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            })
        })
        .map(|line| format!("        {line}\n"))
        .collect::<String>();
    source.push_str(&format!(
        r#"
export function release_audio_thread(instance) {{
    if (wasm !== instance || !instance) throw new Error("Audio thread does not own this Wasm instance");
{resets}    wasm = undefined;
    wasmInstance = undefined;
    wasmModule = undefined;
}}
"#
    ));
    Ok(source)
}

#[cfg(test)]
#[path = "../../tests/build/wasm/audio_thread.rs"]
mod tests;
