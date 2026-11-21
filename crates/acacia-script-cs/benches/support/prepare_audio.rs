use acacia_script_cs::hosting::{
    abi::ManagedHostKind, bridge::CoreClrHost, runtime::CoreClrRuntime,
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub(super) fn prepare(root: &Path, destination: &Path, concurrent_gc: bool) {
    assert!(
        std::env::var_os("ACACIA_BENCH_RUN").is_none(),
        "managed assemblies must be built before benchmark execution"
    );
    let project = root.join("crates/acacia-script-cs/tests/fixtures/ScriptTestAssembly");
    let sdk = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .expect("prepare the pinned .NET SDK");
    let status = sdk
        .command_in(&project)
        .args(["build", "-c", "Release", "-p:AcaciaEditor=true"])
        .status()
        .expect("build the managed processor fixture");
    assert!(status.success(), "managed processor fixture build failed");
    let source = root.join("target/dotnet/bin/ScriptTestAssembly/Release/net10.0");
    let managed = destination.join("managed");
    copy_tree(&source, &managed);
    let config = managed.join("ScriptTestAssembly.runtimeconfig.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(&config).expect("read prepared runtime config")).unwrap();
    let hostfxr = sdk.hostfxr_path().expect("resolve the pinned hostfxr");
    let version = hostfxr
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap();
    assert_eq!(
        json["runtimeOptions"]["framework"]["name"],
        "Microsoft.NETCore.App"
    );
    json["runtimeOptions"]["framework"]["version"] = version.into();
    json["runtimeOptions"]["rollForward"] = "Disable".into();
    let properties = &mut json["runtimeOptions"]["configProperties"];
    if properties.is_null() {
        *properties = serde_json::json!({});
    }
    properties["System.Runtime.TieredCompilation"] = false.into();
    properties["System.GC.Concurrent"] = concurrent_gc.into();
    fs::write(&config, serde_json::to_vec_pretty(&json).unwrap())
        .expect("stage deterministic runtime settings");
    sdk.write_hostfxr_marker(&config)
        .expect("stage the pinned hostfxr marker");
    let (assembly, config) = paths(destination);
    let host =
        CoreClrHost::init(&config, ManagedHostKind::Editor).expect("verify the prepared runtime");
    let actual = loaded_runtime(host.runtime(), &assembly);
    assert_eq!(
        actual,
        sdk.root()
            .join("shared/Microsoft.NETCore.App")
            .join(version)
            .canonicalize()
            .unwrap(),
        "loaded CoreCLR must be the pinned framework"
    );
    let metadata = runtime_metadata(&config, &actual);
    fs::write(
        destination.join("runtime-provenance.json"),
        serde_json::to_vec_pretty(&metadata).unwrap(),
    )
    .expect("retain actual runtime provenance");
}

pub(super) fn paths(destination: &Path) -> (PathBuf, PathBuf) {
    let managed = destination.join("managed");
    for file in [
        "ScriptTestAssembly.dll",
        "ScriptTestAssembly.deps.json",
        "ScriptTestAssembly.runtimeconfig.json",
        "Acacia.Engine.dll",
        acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE,
    ] {
        assert!(
            managed.join(file).is_file(),
            "managed fixture is not prepared: {file}"
        );
    }
    let marker =
        fs::read_to_string(managed.join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE))
            .expect("read prepared hostfxr marker");
    let hostfxr = Path::new(marker.trim());
    assert!(
        hostfxr.is_absolute() && hostfxr.is_file(),
        "the prepared hostfxr marker names no pinned library"
    );
    (
        managed.join("ScriptTestAssembly.dll"),
        managed.join("ScriptTestAssembly.runtimeconfig.json"),
    )
}

fn copy_tree(source: &Path, destination: &Path) {
    fs::create_dir_all(destination)
        .unwrap_or_else(|error| panic!("creating {}: {error}", destination.display()));
    for entry in
        fs::read_dir(source).unwrap_or_else(|error| panic!("reading {}: {error}", source.display()))
    {
        let entry = entry.unwrap();
        let output = destination.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &output);
        } else {
            fs::copy(entry.path(), output).unwrap();
        }
    }
}

pub(super) fn record_runtime(
    destination: &Path,
    runtime: &CoreClrRuntime,
    assembly: &Path,
    config: &Path,
) {
    let directory = loaded_runtime(runtime, assembly);
    let current = runtime_metadata(config, &directory);
    let prepared: BTreeMap<String, String> = serde_json::from_slice(
        &fs::read(destination.join("runtime-provenance.json"))
            .expect("prepared runtime provenance is missing"),
    )
    .unwrap();
    assert_eq!(
        current, prepared,
        "prepared hostfxr, runtime or config changed"
    );
    for name in [
        "hostfxr-sha256",
        "runtime-sha256",
        "runtimeconfig-sha256",
        "runtime-version",
    ] {
        acacia_benchmark_support::record_context(&format!("managed-{name}"), &current[name]);
    }
}

fn loaded_runtime(runtime: &CoreClrRuntime, assembly: &Path) -> PathBuf {
    type Directory = unsafe extern "C" fn(*mut u8, i32) -> i32;
    // SAFETY: RuntimeDirectory exports this exact C ABI and copies into a caller-owned buffer.
    let directory: Directory = unsafe {
        runtime.get_function_pointer(
            assembly,
            "ScriptTestAssembly.AudioProcessorProbe, ScriptTestAssembly",
            "RuntimeDirectory",
        )
    }
    .expect("resolve actual runtime directory");
    // SAFETY: a zero-capacity query reads no buffer and returns the required byte length.
    let length = unsafe { directory(std::ptr::null_mut(), 0) };
    assert!(
        (1..=32_768).contains(&length),
        "invalid managed runtime path length"
    );
    let mut buffer = vec![0; length as usize];
    // SAFETY: the live buffer owns exactly the requested writable capacity.
    assert_eq!(unsafe { directory(buffer.as_mut_ptr(), length) }, length);
    PathBuf::from(String::from_utf8(buffer).unwrap())
        .canonicalize()
        .expect("loaded runtime directory must exist")
}

fn runtime_metadata(config: &Path, runtime: &Path) -> BTreeMap<String, String> {
    let hostfxr = acacia_script_cs::hosting::hostfxr::discover_hostfxr(config.parent().unwrap())
        .expect("resolve the exact loaded hostfxr marker");
    let mut files = BTreeMap::new();
    hash_tree(runtime, runtime, &mut files);
    let runtime_hash = digest(&serde_json::to_vec(&files).unwrap());
    BTreeMap::from([
        (
            "hostfxr-path".into(),
            hostfxr.to_string_lossy().into_owned(),
        ),
        ("hostfxr-sha256".into(), digest(&fs::read(hostfxr).unwrap())),
        (
            "runtime-path".into(),
            runtime.to_string_lossy().into_owned(),
        ),
        (
            "runtime-version".into(),
            runtime.file_name().unwrap().to_str().unwrap().into(),
        ),
        ("runtime-sha256".into(), runtime_hash),
        (
            "runtimeconfig-sha256".into(),
            digest(&fs::read(config).unwrap()),
        ),
    ])
}

fn hash_tree(root: &Path, path: &Path, files: &mut BTreeMap<String, String>) {
    for entry in fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        assert!(!kind.is_symlink(), "runtime payload must be self contained");
        if kind.is_dir() {
            hash_tree(root, &entry.path(), files);
        } else {
            assert!(
                kind.is_file(),
                "runtime payload contains an unsupported entry"
            );
            let relative = entry
                .path()
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            files.insert(relative, digest(&fs::read(entry.path()).unwrap()));
        }
    }
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
