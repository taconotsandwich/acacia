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
