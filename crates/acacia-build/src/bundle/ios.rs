use std::collections::BTreeMap;
use std::path::{Component, Path};

use acacia_fs::{WalkOptions, copy_dir_if_exists, walk_files};
use acacia_project::bundle_staging::{
    StagedDestinations, native_library_applies, portable_bundle_path, reserve_destination,
    stage_native_libraries, stage_resources,
};
use acacia_project::manifest::BundleSection;

use crate::platform::TargetPlatform;

use super::apple::{append_declared_info_plist, xml_escaped};
use super::{find_named_or_ext, identifier_suffix};

#[path = "ios/xcode.rs"]
mod xcode;

const REQUIRED_INFO_PLIST_KEYS: [&str; 9] = [
    "CFBundleExecutable",
    "CFBundleIdentifier",
    "CFBundleName",
    "CFBundlePackageType",
    "CFBundleVersion",
    "MinimumOSVersion",
    "UILaunchScreen",
    "UISupportedInterfaceOrientations",
    "UIApplicationSceneManifest",
];

/// Oldest iOS the generated project targets. Xcode 26 and 27 refuse deployment
/// targets below 15.0, so the floor follows the SDK's supported range.
pub(super) const IOS_DEPLOYMENT_TARGET: &str = "15.0";

pub fn bundle_ios(
    output_dir: &Path,
    app_name: &str,
    linked_dir: &Path,
    source_project_dir: &Path,
    bundle: &BundleSection,
    target: TargetPlatform,
    project_tests: bool,
) -> Result<(), std::io::Error> {
    // Device and simulator share every file; they differ only in which SDK
    // Xcode links against. `aarch64-apple-ios-sim` -> iphonesimulator,
    // `aarch64-apple-ios` -> iphoneos.
    let sdkroot = if target == TargetPlatform::IosSimulator {
        "iphonesimulator"
    } else {
        "iphoneos"
    };
    let project_dir = output_dir.join(format!("{app_name}-ios"));
    let app_dir = project_dir.join("App");
    let libraries_dir = project_dir.join("Libraries");
    let sources_dir = project_dir.join("Sources");
    let xcodeproj_dir = project_dir.join(format!("{app_name}.xcodeproj"));

    std::fs::create_dir_all(&app_dir)?;
    std::fs::create_dir_all(&libraries_dir)?;
    std::fs::create_dir_all(&sources_dir)?;
    std::fs::create_dir_all(&xcodeproj_dir)?;

    let runtime = find_named_or_ext(linked_dir, "libacacia_runtime.a", "a").ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "missing iOS runtime static library",
        )
    })?;
    let runtime_destination = libraries_dir.join("libacacia_runtime.a");
    std::fs::copy(runtime, &runtime_destination)?;
    let mut destinations = StagedDestinations::new(target.package_token());
    reserve_destination(
        &mut destinations,
        &runtime_destination,
        "Acacia iOS runtime archive",
    )?;
    // iOS app bundles are flat: resources must land at the `.app` root, not in a
    // `Resources/` subdirectory (that is the macOS layout, which MobileInstallation
    // rejects with "bundle format unrecognized"). Stage `data`/`scripts` directly
    // under the project dir so the pbxproj folder references copy them to
    // `<App>.app/data` and `<App>.app/scripts`, where the runtime's data-dir
    // discovery probes first (the executable's sibling `data`).
    copy_dir_if_exists(&linked_dir.join("data"), &project_dir.join("data"))?;
    copy_dir_if_exists(&linked_dir.join("scripts"), &project_dir.join("scripts"))?;

    // When the C# scripts were built as a NativeAOT static archive, stage the
    // managed game assembly and the runtime-pack libraries it needs into
    // Libraries/ and statically link them via OTHER_LDFLAGS. CoreCLR (dev)
    // builds carry no archive, so this is a no-op and the app links only the
    // Rust runtime.
    // Runtime registrations live in linker sections, without ordinary symbol
    // references from main. Load every archive member before section stripping
    // so authored scripts and tests reach the final app's registration tables.
    let mut ldflags = vec![
        "-force_load".to_string(),
        "$(PROJECT_DIR)/Libraries/libacacia_runtime.a".to_string(),
        "-lobjc".to_string(),
        "-liconv".to_string(),
    ];
    ldflags.extend(stage_ios_declared_archives(
        source_project_dir,
        bundle,
        target.package_token(),
        &libraries_dir,
        &mut destinations,
    )?);
    if let Some(managed) = stage_ios_managed_link(linked_dir, &libraries_dir, &mut destinations)? {
        ldflags.extend(managed);
        // The managed archive and link manifest are build inputs, not runtime
        // resources - drop them from the staged `scripts/` payload.
        let bundle_scripts = project_dir.join("scripts");
        let _ = std::fs::remove_file(bundle_scripts.join("aot-ios-link.manifest"));
        if bundle_scripts.exists() {
            for entry in std::fs::read_dir(&bundle_scripts)? {
                let path = entry?.path();
                if path.extension().and_then(|e| e.to_str()) == Some("a") {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }
    let bundle_resources_dir = project_dir.join("BundleResources");
    let staged_resources = stage_resources(
        source_project_dir,
        bundle,
        target.package_token(),
        &bundle_resources_dir,
        &mut StagedDestinations::new(target.package_token()),
    )?;
    let bundle_resources =
        ios_bundle_resource_references(&bundle_resources_dir, &staged_resources, app_name)?;
    let bundle_id_suffix = identifier_suffix(app_name, project_tests);

    std::fs::write(
        sources_dir.join("main.m"),
        if project_tests {
            TEST_MAIN
        } else {
            r#"#import <UIKit/UIKit.h>

extern int acacia_runtime_run_native(void);

int main(int argc, char * argv[]) {
    @autoreleasepool {
        return acacia_runtime_run_native();
    }
}
"#
        },
    )?;
    std::fs::write(
        app_dir.join("Info.plist"),
        build_info_plist(
            app_name,
            &bundle_id_suffix,
            &bundle.ios.info_plist,
            project_tests,
        )?,
    )?;
    std::fs::write(
        xcodeproj_dir.join("project.pbxproj"),
        xcode::ios_pbxproj(
            app_name,
            &bundle_id_suffix,
            sdkroot,
            IOS_DEPLOYMENT_TARGET,
            &ldflags,
            &bundle_resources,
        ),
    )?;
    let readme = if target == TargetPlatform::IosSimulator {
        "This bundle contains an Xcode project, the Acacia iOS runtime static library, Objective-C entrypoint, Info.plist, and staged resources. It targets the iOS Simulator (SDKROOT=iphonesimulator); build with `xcodebuild -project <name>.xcodeproj -sdk iphonesimulator` and run via `xcrun simctl install/launch` (no code signing required).\n"
    } else {
        "This bundle contains an Xcode project, the Acacia iOS runtime static library, Objective-C entrypoint, Info.plist, and staged resources. It targets iOS devices (SDKROOT=iphoneos); use Xcode signing to produce an installable IPA.\n"
    };
    std::fs::write(project_dir.join("README.txt"), readme)?;

    Ok(())
}

const TEST_MAIN: &str = r#"#import <UIKit/UIKit.h>
extern int acacia_runtime_run_native(void);

// The headless test host does not link the rendering/window backend. It still
// adopts UIKit's scene lifecycle, with no window or rendering callbacks.
@interface AcaciaTestSceneDelegate : UIResponder <UIWindowSceneDelegate>
@end
@implementation AcaciaTestSceneDelegate
@end

@interface AcaciaTestAppDelegate : UIResponder <UIApplicationDelegate>
@end
@implementation AcaciaTestAppDelegate
- (BOOL)application:(UIApplication *)application didFinishLaunchingWithOptions:(NSDictionary *)options {
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        acacia_runtime_run_native();
    });
    return YES;
}
@end

int main(int argc, char * argv[]) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass([AcaciaTestAppDelegate class]));
    }
}
"#;

fn build_info_plist(
    app_name: &str,
    bundle_id_suffix: &str,
    declared: &std::collections::HashMap<String, toml::Value>,
    project_tests: bool,
) -> Result<String, std::io::Error> {
    let name = xml_escaped(app_name);
    let identifier = xml_escaped(bundle_id_suffix);
    let scene_delegate = if project_tests {
        "AcaciaTestSceneDelegate"
    } else {
        "AcaciaSceneDelegate"
    };
    let deployment_target = IOS_DEPLOYMENT_TARGET;
    let mut plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>{name}</string>
    <key>CFBundleIdentifier</key>
    <string>com.acacia.{identifier}</string>
    <key>CFBundleName</key>
    <string>{name}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleVersion</key>
    <string>1.0</string>
    <key>MinimumOSVersion</key>
    <string>{deployment_target}</string>
    <key>UILaunchScreen</key>
    <dict/>
    <key>UIApplicationSceneManifest</key>
    <dict>
        <key>UIApplicationSupportsMultipleScenes</key>
        <false/>
        <key>UISceneConfigurations</key>
        <dict>
            <key>UIWindowSceneSessionRoleApplication</key>
            <array>
                <dict>
                    <key>UISceneConfigurationName</key>
                    <string>Acacia</string>
                    <key>UISceneClassName</key>
                    <string>UIWindowScene</string>
                    <key>UISceneDelegateClassName</key>
                    <string>{scene_delegate}</string>
                </dict>
            </array>
        </dict>
    </dict>
    <key>UISupportedInterfaceOrientations</key>
    <array>
        <string>UIInterfaceOrientationPortrait</string>
        <string>UIInterfaceOrientationLandscapeLeft</string>
        <string>UIInterfaceOrientationLandscapeRight</string>
    </array>"#,
    );
    append_declared_info_plist(
        &mut plist,
        declared,
        &REQUIRED_INFO_PLIST_KEYS,
        "bundle.ios.info_plist",
    )?;
    plist.push_str("\n</dict>\n</plist>");
    Ok(plist)
}

/// Stage the managed NativeAOT archive plus the runtime-pack libraries it links
/// against (recorded in `aot-ios-link.manifest`) into `libraries_dir`, and
/// return the `OTHER_LDFLAGS` entries that statically link the managed runtime
/// into the app. Returns `None` when no static archive was produced (CoreCLR
/// builds), leaving the app with the Rust runtime only.
fn stage_ios_managed_link(
    linked_dir: &Path,
    libraries_dir: &Path,
    destinations: &mut StagedDestinations,
) -> Result<Option<Vec<String>>, std::io::Error> {
    let scripts_dir = linked_dir.join("scripts");
    let manifest_path = scripts_dir.join("aot-ios-link.manifest");
    if !manifest_path.exists() {
        return Ok(None);
    }

    // The managed game assembly is the single static archive under scripts/.
    let Some(managed) = walk_files(&scripts_dir, WalkOptions::default().missing_dir_empty())?
        .into_iter()
        .find(|p| p.extension().and_then(|e| e.to_str()) == Some("a"))
    else {
        return Ok(None);
    };
    let managed_name = managed
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "managed archive has no name",
            )
        })?
        .to_string();
    let managed_destination = libraries_dir.join(&managed_name);
    reserve_destination(
        destinations,
        &managed_destination,
        "managed NativeAOT archive",
    )?;
    std::fs::copy(&managed, &managed_destination)?;

    // `-force_load` keeps the whole managed archive so NativeAOT runtime
    // initialization and reflection metadata are not dead-stripped.
    let mut flags = vec![
        "-force_load".to_string(),
        format!("$(PROJECT_DIR)/Libraries/{managed_name}"),
    ];

    let manifest = std::fs::read_to_string(&manifest_path)?;
    for line in manifest.lines() {
        let line = line.trim();
        if let Some(lib) = line.strip_prefix("LIB:") {
            let lib_path = Path::new(lib);
            let Some(name) = lib_path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if lib_path.exists() {
                let destination = libraries_dir.join(name);
                reserve_destination(
                    destinations,
                    &destination,
                    "managed NativeAOT runtime archive",
                )?;
                std::fs::copy(lib_path, destination)?;
                flags.push(format!("$(PROJECT_DIR)/Libraries/{name}"));
            }
        } else if let Some(framework) = line.strip_prefix("FRAMEWORK:") {
            flags.push("-framework".to_string());
            flags.push(framework.to_string());
        } else if let Some(syslib) = line.strip_prefix("SYSLIB:") {
            flags.push(format!("-l{syslib}"));
        }
    }
    // The runtime pack's Apple bindings (Network, CryptoKit) link against the
    // Swift runtime libraries.
    flags.push("-L/usr/lib/swift".to_string());

    Ok(Some(flags))
}

fn stage_ios_declared_archives(
    project_dir: &Path,
    bundle: &BundleSection,
    platform: &str,
    libraries_dir: &Path,
    destinations: &mut StagedDestinations,
) -> Result<Vec<String>, std::io::Error> {
    for library in &bundle.native_libraries {
        if !native_library_applies(library, platform) {
            continue;
        }
        let extension = portable_bundle_path(&library.source)
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_owned);
        if extension.as_deref() != Some("a") {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "bundle native library source '{}' must be a static .a archive for {platform}",
                    library.source
                ),
            ));
        }
    }

    let archives =
        stage_native_libraries(project_dir, bundle, platform, libraries_dir, destinations)?;
    let mut flags = Vec::with_capacity(archives.len() * 2);
    for archive in archives {
        let name = archive
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "staged iOS native archive has no file name",
                )
            })?;
        flags.push("-force_load".to_string());
        flags.push(format!("$(PROJECT_DIR)/Libraries/{name}"));
    }
    Ok(flags)
}

fn ios_bundle_resource_references(
    resources_dir: &Path,
    staged: &[std::path::PathBuf],
    app_name: &str,
) -> Result<Vec<xcode::BundleResourceReference>, std::io::Error> {
    let mut resources = BTreeMap::new();
    for destination in staged {
        let relative = destination.strip_prefix(resources_dir).map_err(|error| {
            std::io::Error::other(format!(
                "staged iOS bundle resource escaped its resource root: {error}"
            ))
        })?;
        let Some(Component::Normal(top_level)) = relative.components().next() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "an iOS bundle resource must have a non-empty destination",
            ));
        };
        let name = top_level.to_string_lossy().into_owned();
        if matches!(
            name.to_lowercase().as_str(),
            "data" | "scripts" | "info.plist"
        ) || name.to_lowercase() == app_name.to_lowercase()
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "iOS bundle resource destination '{name}' conflicts with a generated app payload"
                ),
            ));
        }
        let path = resources_dir.join(top_level);
        resources
            .entry(name.clone())
            .or_insert_with(|| xcode::BundleResourceReference {
                name,
                path: format!("BundleResources/{}", top_level.to_string_lossy()),
                is_directory: path.is_dir(),
            });
    }
    Ok(resources.into_values().collect())
}
