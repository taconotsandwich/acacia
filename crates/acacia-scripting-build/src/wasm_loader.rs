/// Generate the JavaScript loader that wires up Rust engine WASM and C# scripts WASM
/// with a shared memory and JS trampolines.
pub fn generate_loader(
    engine_wasm_path: &str,
    scripts_wasm_path: &str,
    initial_pages: u32,
    max_pages: u32,
) -> String {
    format!(
        r#"(async function() {{
    const memory = new WebAssembly.Memory({{ initial: {initial_pages}, maximum: {max_pages} }});

    // Trampoline stubs -- patched after scripts module loads
    let managed_on_start = () => {{}};
    let managed_on_update = () => {{}};
    let managed_on_fixed_update = () => {{}};
    let managed_on_late_update = () => {{}};
    let managed_on_destroy = () => {{}};

    const engineImports = {{
        acacia_managed: {{
            managed_on_start: (gc, ent) => managed_on_start(gc, ent),
            managed_on_update: (gc, ent, dt) => managed_on_update(gc, ent, dt),
            managed_on_fixed_update: (gc, ent, fdt) => managed_on_fixed_update(gc, ent, fdt),
            managed_on_late_update: (gc, ent, dt) => managed_on_late_update(gc, ent, dt),
            managed_on_destroy: (gc, ent) => managed_on_destroy(gc, ent),
        }},
        env: {{ memory }},
    }};

    const [engineModule, scriptsModule] = await Promise.all([
        WebAssembly.compileStreaming(fetch("{engine_wasm_path}")),
        WebAssembly.compileStreaming(fetch("{scripts_wasm_path}")),
    ]);

    const engine = await WebAssembly.instantiate(engineModule, engineImports);

    // Build imports for the scripts module from engine exports
    const scriptsImports = {{ acacia_ffi: engine.exports, env: {{ memory }} }};
    const scripts = await WebAssembly.instantiate(scriptsModule, scriptsImports);

    // Patch trampolines
    managed_on_start = scripts.exports.managed_on_start;
    managed_on_update = scripts.exports.managed_on_update;
    managed_on_fixed_update = scripts.exports.managed_on_fixed_update;
    managed_on_late_update = scripts.exports.managed_on_late_update;
    managed_on_destroy = scripts.exports.managed_on_destroy;

    // Call engine init
    if (engine.exports.acacia_managed_init) {{
        engine.exports.acacia_managed_init();
    }}
}})();
"#,
        initial_pages = initial_pages,
        max_pages = max_pages,
        engine_wasm_path = engine_wasm_path,
        scripts_wasm_path = scripts_wasm_path,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_loader_embeds_engine_path() {
        let js = generate_loader("engine.wasm", "scripts/output.wasm", 256, 16384);
        assert!(js.contains(r#"fetch("engine.wasm")"#));
    }

    #[test]
    fn generate_loader_embeds_scripts_path() {
        let js = generate_loader("engine.wasm", "scripts/output.wasm", 256, 16384);
        assert!(js.contains(r#"fetch("scripts/output.wasm")"#));
    }

    #[test]
    fn generate_loader_embeds_memory_pages() {
        let js = generate_loader("engine.wasm", "scripts/output.wasm", 256, 16384);
        assert!(js.contains("initial: 256"));
        assert!(js.contains("maximum: 16384"));
    }

    #[test]
    fn generate_loader_has_trampoline_stubs() {
        let js = generate_loader("engine.wasm", "scripts/output.wasm", 256, 16384);
        assert!(js.contains("managed_on_start"));
        assert!(js.contains("managed_on_update"));
        assert!(js.contains("managed_on_fixed_update"));
        assert!(js.contains("managed_on_late_update"));
        assert!(js.contains("managed_on_destroy"));
    }

    #[test]
    fn generate_loader_patches_trampolines() {
        let js = generate_loader("engine.wasm", "scripts/output.wasm", 256, 16384);
        assert!(js.contains("managed_on_start = scripts.exports.managed_on_start"));
        assert!(js.contains("managed_on_update = scripts.exports.managed_on_update"));
    }

    #[test]
    fn generate_loader_has_acacia_ffi_imports() {
        let js = generate_loader("engine.wasm", "scripts/output.wasm", 256, 16384);
        assert!(js.contains("acacia_ffi: engine.exports"));
    }

    #[test]
    fn generate_loader_has_init_guard() {
        let js = generate_loader("engine.wasm", "scripts/output.wasm", 256, 16384);
        assert!(js.contains("acacia_managed_init"));
    }

    #[test]
    fn generate_loader_custom_paths() {
        let js = generate_loader("dist/runtime.wasm", "dist/game.wasm", 128, 4096);
        assert!(js.contains(r#"fetch("dist/runtime.wasm")"#));
        assert!(js.contains(r#"fetch("dist/game.wasm")"#));
        assert!(js.contains("initial: 128"));
        assert!(js.contains("maximum: 4096"));
    }
}
