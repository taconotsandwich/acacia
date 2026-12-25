use std::fs;

use super::*;

#[test]
fn a_bundle_with_the_managed_engine_ships_the_whole_dotnet_sdk() {
    let temp = tempfile::tempdir().unwrap();
    let sdk = temp.path().join("cache/sdk");
    fs::create_dir_all(sdk.join("sdk/10.0.403")).unwrap();
    for file in [
        "dotnet",
        "LICENSE.txt",
        "ThirdPartyNotices.txt",
        "sdk/10.0.403/dotnet.dll",
    ] {
        fs::write(sdk.join(file), file).unwrap();
    }
    for bundle in [
        Bundle::prefix(temp.path().join("tree")),
        Bundle::macos(temp.path().join("acacia.app/Contents")),
    ] {
        fs::create_dir_all(bundle.dotnet_dir()).unwrap();
        ship_dotnet_sdk(&bundle, || Ok(sdk.clone())).unwrap();
        for file in [
            "dotnet",
            "LICENSE.txt",
            "ThirdPartyNotices.txt",
            "sdk/10.0.403/dotnet.dll",
        ] {
            assert_eq!(
                fs::read_to_string(bundle.dotnet_toolchain_dir().join(file)).unwrap(),
                file
            );
        }
    }
}

#[test]
fn a_bundle_without_the_managed_engine_provisions_no_dotnet_sdk() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = Bundle::prefix(temp.path().join("tree"));
    fs::create_dir_all(bundle.native_libs_dir()).unwrap();
    ship_dotnet_sdk(&bundle, || panic!("nothing in this bundle builds C#")).unwrap();
    assert!(!bundle.dotnet_toolchain_dir().exists());
}

/// A nasm as an installed package keeps it: `bin/nasm`, and the license in
/// `share/licenses/nasm` when `licensed`.
fn nasm_prefix(root: &Path, licensed: bool) -> PathBuf {
    let nasm = root.join("bin/nasm");
    fs::create_dir_all(root.join("bin")).unwrap();
    fs::write(&nasm, "the program").unwrap();
    if licensed {
        fs::create_dir_all(root.join("share/licenses/nasm")).unwrap();
        fs::write(root.join("share/licenses/nasm/LICENSE"), "the license").unwrap();
    }
    nasm
}

#[test]
fn a_bundle_ships_nasm_with_its_license() {
    let temp = tempfile::tempdir().unwrap();
    let nasm = nasm_prefix(&temp.path().join("nasm"), true);
    let bundle = Bundle::prefix(temp.path().join("tree"));
    ship_nasm(&bundle, Some(nasm)).unwrap();
    for (file, contents) in [("nasm", "the program"), ("LICENSE", "the license")] {
        assert_eq!(fs::read_to_string(bundle.nasm_dir().join(file)).unwrap(), contents);
    }
}

#[cfg(unix)]
#[test]
fn a_linked_nasm_ships_with_the_license_of_the_program_it_names() {
    let temp = tempfile::tempdir().unwrap();
    let nasm = nasm_prefix(&temp.path().join("nasm"), true);
    let link = temp.path().join("links/bin/nasm");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&nasm, &link).unwrap();
    let bundle = Bundle::prefix(temp.path().join("tree"));
    ship_nasm(&bundle, Some(link)).unwrap();
    assert!(fs::symlink_metadata(bundle.nasm_dir().join("nasm")).unwrap().is_file());
    assert!(bundle.nasm_dir().join("LICENSE").is_file());
}

#[test]
fn a_bundle_is_refused_without_nasm_or_its_license() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = Bundle::prefix(temp.path().join("tree"));
    let missing = ship_nasm(&bundle, None).unwrap_err();
    assert_eq!(missing.to_string(), "nasm is required");

    let nasm = nasm_prefix(&temp.path().join("nasm"), false);
    let unlicensed = ship_nasm(&bundle, Some(nasm)).unwrap_err().to_string();
    assert!(unlicensed.contains("share/licenses/nasm/LICENSE"), "{unlicensed}");
}
