#![cfg(not(target_arch = "wasm32"))]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use acacia_script_cs::test_harness::CoreClrTestHost;
use acacia_scripting_build::script_test_assembly::{ScriptTestAssemblyPaths, build_script_test_assembly};

#[path = "../benches/support/audio_processors.rs"]
mod workload;

fn staged() -> &'static ScriptTestAssemblyPaths {
    static PATHS: OnceLock<ScriptTestAssemblyPaths> = OnceLock::new();
    PATHS.get_or_init(|| {
        acacia_audio_ffi::retain_domain_ffi_exports();
        acacia_audio_ffi::register();
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        build_script_test_assembly(&workspace).expect("stage ScriptTestAssembly")
    })
}

fn host() -> (&'static CoreClrTestHost, PathBuf) {
    let paths = staged();
    let host = CoreClrTestHost::shared(&paths.runtime_config).expect("CoreCLR host init should succeed");
    (host, paths.assembly_dll.clone())
}

#[test]
fn managed_audio_processors_render_in_the_native_world_under_gc_pressure() {
    let (host, assembly) = host();
    let _serial = host.serial();
    for on_voice in [false, true] {
        workload::dsp(host.runtime(), &assembly, on_voice, true, workload::unmeasured);
    }
}

#[test]
fn managed_spatializer_survives_unregister_until_the_voice_is_reclaimed() {
    let (host, assembly) = host();
    let _serial = host.serial();
    workload::spatializer(host.runtime(), &assembly, true, workload::unmeasured);
}
