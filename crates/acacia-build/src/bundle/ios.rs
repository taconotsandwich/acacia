use std::path::Path;

use crate::platform::TargetPlatform;

use super::{collect_files, copy_optional_dir, find_named_or_ext, sanitize_identifier};

pub fn bundle_ios(
    output_dir: &Path,
    app_name: &str,
    linked_dir: &Path,
    target: TargetPlatform,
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
    std::fs::copy(runtime, libraries_dir.join("libacacia_runtime.a"))?;
    // iOS app bundles are flat: resources must land at the `.app` root, not in a
    // `Resources/` subdirectory (that is the macOS layout, which MobileInstallation
    // rejects with "bundle format unrecognized"). Stage `data`/`scripts` directly
    // under the project dir so the pbxproj folder references copy them to
    // `<App>.app/data` and `<App>.app/scripts`, where the runtime's data-dir
    // discovery probes first (the executable's sibling `data`).
    copy_optional_dir(&linked_dir.join("data"), &project_dir.join("data"))?;
    copy_optional_dir(&linked_dir.join("scripts"), &project_dir.join("scripts"))?;

    // When the C# scripts were built as a NativeAOT static archive, stage the
    // managed game assembly and the runtime-pack libraries it needs into
    // Libraries/ and statically link them via OTHER_LDFLAGS. CoreCLR (dev)
    // builds carry no archive, so this is a no-op and the app links only the
    // Rust runtime.
    let mut ldflags = vec![
        "-lacacia_runtime".to_string(),
        "-lobjc".to_string(),
        "-liconv".to_string(),
    ];
    if let Some(managed) = stage_ios_managed_link(linked_dir, &libraries_dir)? {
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

    std::fs::write(
        sources_dir.join("main.m"),
        r#"#import <UIKit/UIKit.h>

extern void acacia_runtime_run_native(void);

int main(int argc, char * argv[]) {
    @autoreleasepool {
        acacia_runtime_run_native();
        return 0;
    }
}
"#,
    )?;
    std::fs::write(
        app_dir.join("Info.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>{app_name}</string>
    <key>CFBundleIdentifier</key>
    <string>com.acacia.{id}</string>
    <key>CFBundleName</key>
    <string>{app_name}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleVersion</key>
    <string>1.0</string>
    <key>MinimumOSVersion</key>
    <string>13.0</string>
    <key>UILaunchScreen</key>
    <dict/>
    <key>UISupportedInterfaceOrientations</key>
    <array>
        <string>UIInterfaceOrientationPortrait</string>
        <string>UIInterfaceOrientationLandscapeLeft</string>
        <string>UIInterfaceOrientationLandscapeRight</string>
    </array>
</dict>
</plist>
"#,
            app_name = app_name,
            id = sanitize_identifier(app_name),
        ),
    )?;
    std::fs::write(
        xcodeproj_dir.join("project.pbxproj"),
        ios_pbxproj(app_name, &sanitize_identifier(app_name), sdkroot, &ldflags),
    )?;
    let readme = if target == TargetPlatform::IosSimulator {
        "This bundle contains an Xcode project, the Acacia iOS runtime static library, Objective-C entrypoint, Info.plist, and staged resources. It targets the iOS Simulator (SDKROOT=iphonesimulator); build with `xcodebuild -project <name>.xcodeproj -sdk iphonesimulator` and run via `xcrun simctl install/launch` (no code signing required).\n"
    } else {
        "This bundle contains an Xcode project, the Acacia iOS runtime static library, Objective-C entrypoint, Info.plist, and staged resources. It targets iOS devices (SDKROOT=iphoneos); use Xcode signing to produce an installable IPA.\n"
    };
    std::fs::write(project_dir.join("README.txt"), readme)?;

    Ok(())
}

/// Stage the managed NativeAOT archive plus the runtime-pack libraries it links
/// against (recorded in `aot-ios-link.manifest`) into `libraries_dir`, and
/// return the `OTHER_LDFLAGS` entries that statically link the managed runtime
/// into the app. Returns `None` when no static archive was produced (CoreCLR
/// builds), leaving the app with the Rust runtime only.
fn stage_ios_managed_link(
    linked_dir: &Path,
    libraries_dir: &Path,
) -> Result<Option<Vec<String>>, std::io::Error> {
    let scripts_dir = linked_dir.join("scripts");
    let manifest_path = scripts_dir.join("aot-ios-link.manifest");
    if !manifest_path.exists() {
        return Ok(None);
    }

    // The managed game assembly is the single static archive under scripts/.
    let Some(managed) = collect_files(&scripts_dir)?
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
    std::fs::copy(&managed, libraries_dir.join(&managed_name))?;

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
                std::fs::copy(lib_path, libraries_dir.join(name))?;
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

fn ios_pbxproj(
    app_name: &str,
    bundle_id_suffix: &str,
    sdkroot: &str,
    ldflags: &[String],
) -> String {
    // pbxproj array form, one quoted flag per line, so paths with `$(...)` and
    // dotted archive names survive without manual shell quoting.
    let other_ldflags = ldflags
        .iter()
        .map(|flag| format!("                    \"{flag}\","))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        r#"// !$*UTF8*$!
{{
    archiveVersion = 1;
    classes = {{}};
    objectVersion = 56;
    objects = {{
        000000000000000000000001 /* Project object */ = {{
            isa = PBXProject;
            attributes = {{
                LastUpgradeCheck = 1500;
                TargetAttributes = {{
                    000000000000000000000002 = {{
                        CreatedOnToolsVersion = 15.0;
                    }};
                }};
            }};
            buildConfigurationList = 000000000000000000000020 /* Build configuration list for PBXProject */;
            compatibilityVersion = "Xcode 14.0";
            developmentRegion = en;
            hasScannedForEncodings = 0;
            knownRegions = (en, Base);
            mainGroup = 000000000000000000000003;
            productRefGroup = 000000000000000000000004;
            projectDirPath = "";
            projectRoot = "";
            targets = (000000000000000000000002);
        }};
        000000000000000000000002 /* {app_name} */ = {{
            isa = PBXNativeTarget;
            buildConfigurationList = 000000000000000000000030 /* Build configuration list for PBXNativeTarget */;
            buildPhases = (
                000000000000000000000010 /* Sources */,
                000000000000000000000011 /* Frameworks */,
                000000000000000000000012 /* Resources */,
            );
            buildRules = ();
            dependencies = ();
            name = "{app_name}";
            productName = "{app_name}";
            productReference = 000000000000000000000005 /* {app_name}.app */;
            productType = "com.apple.product-type.application";
        }};
        000000000000000000000003 = {{
            isa = PBXGroup;
            children = (
                000000000000000000000006 /* Sources */,
                000000000000000000000007 /* Resources */,
                000000000000000000000008 /* Libraries */,
                000000000000000000000009 /* App */,
                00000000000000000000000A /* Frameworks */,
                000000000000000000000004 /* Products */,
            );
            sourceTree = "<group>";
        }};
        00000000000000000000000A /* Frameworks */ = {{
            isa = PBXGroup;
            children = (
                000000000000000000000060 /* Metal.framework */,
                000000000000000000000061 /* QuartzCore.framework */,
                000000000000000000000062 /* UIKit.framework */,
                000000000000000000000063 /* Foundation.framework */,
                000000000000000000000064 /* CoreFoundation.framework */,
                000000000000000000000065 /* CoreGraphics.framework */,
                000000000000000000000066 /* Security.framework */,
                000000000000000000000067 /* AudioToolbox.framework */,
                000000000000000000000068 /* CoreAudio.framework */,
            );
            name = Frameworks;
            sourceTree = "<group>";
        }};
        000000000000000000000004 /* Products */ = {{
            isa = PBXGroup;
            children = (000000000000000000000005 /* {app_name}.app */);
            name = Products;
            sourceTree = "<group>";
        }};
        000000000000000000000006 /* Sources */ = {{
            isa = PBXGroup;
            children = (000000000000000000000040 /* main.m */);
            path = Sources;
            sourceTree = "<group>";
        }};
        000000000000000000000007 /* Resources */ = {{
            isa = PBXGroup;
            children = (
                000000000000000000000041 /* data */,
                000000000000000000000044 /* scripts */,
            );
            name = Resources;
            sourceTree = "<group>";
        }};
        000000000000000000000008 /* Libraries */ = {{
            isa = PBXGroup;
            children = (000000000000000000000042 /* libacacia_runtime.a */);
            path = Libraries;
            sourceTree = "<group>";
        }};
        000000000000000000000009 /* App */ = {{
            isa = PBXGroup;
            children = (000000000000000000000043 /* Info.plist */);
            path = App;
            sourceTree = "<group>";
        }};
        000000000000000000000005 /* {app_name}.app */ = {{
            isa = PBXFileReference;
            explicitFileType = wrapper.application;
            includeInIndex = 0;
            path = "{app_name}.app";
            sourceTree = BUILT_PRODUCTS_DIR;
        }};
        000000000000000000000040 /* main.m */ = {{
            isa = PBXFileReference;
            lastKnownFileType = sourcecode.c.objc;
            path = main.m;
            sourceTree = "<group>";
        }};
        000000000000000000000041 /* data */ = {{
            isa = PBXFileReference;
            lastKnownFileType = folder;
            path = data;
            sourceTree = "<group>";
        }};
        000000000000000000000044 /* scripts */ = {{
            isa = PBXFileReference;
            lastKnownFileType = folder;
            path = scripts;
            sourceTree = "<group>";
        }};
        000000000000000000000042 /* libacacia_runtime.a */ = {{
            isa = PBXFileReference;
            lastKnownFileType = archive.ar;
            path = libacacia_runtime.a;
            sourceTree = "<group>";
        }};
        000000000000000000000043 /* Info.plist */ = {{
            isa = PBXFileReference;
            lastKnownFileType = text.plist.xml;
            path = Info.plist;
            sourceTree = "<group>";
        }};
        000000000000000000000060 /* Metal.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = Metal.framework;
            path = System/Library/Frameworks/Metal.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000061 /* QuartzCore.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = QuartzCore.framework;
            path = System/Library/Frameworks/QuartzCore.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000062 /* UIKit.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = UIKit.framework;
            path = System/Library/Frameworks/UIKit.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000063 /* Foundation.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = Foundation.framework;
            path = System/Library/Frameworks/Foundation.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000064 /* CoreFoundation.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = CoreFoundation.framework;
            path = System/Library/Frameworks/CoreFoundation.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000065 /* CoreGraphics.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = CoreGraphics.framework;
            path = System/Library/Frameworks/CoreGraphics.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000066 /* Security.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = Security.framework;
            path = System/Library/Frameworks/Security.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000067 /* AudioToolbox.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = AudioToolbox.framework;
            path = System/Library/Frameworks/AudioToolbox.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000068 /* CoreAudio.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = CoreAudio.framework;
            path = System/Library/Frameworks/CoreAudio.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000050 /* main.m in Sources */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000040 /* main.m */;
        }};
        000000000000000000000051 /* libacacia_runtime.a in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000042 /* libacacia_runtime.a */;
        }};
        000000000000000000000052 /* data in Resources */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000041 /* data */;
        }};
        000000000000000000000053 /* scripts in Resources */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000044 /* scripts */;
        }};
        000000000000000000000070 /* Metal.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000060 /* Metal.framework */;
        }};
        000000000000000000000071 /* QuartzCore.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000061 /* QuartzCore.framework */;
        }};
        000000000000000000000072 /* UIKit.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000062 /* UIKit.framework */;
        }};
        000000000000000000000073 /* Foundation.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000063 /* Foundation.framework */;
        }};
        000000000000000000000074 /* CoreFoundation.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000064 /* CoreFoundation.framework */;
        }};
        000000000000000000000075 /* CoreGraphics.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000065 /* CoreGraphics.framework */;
        }};
        000000000000000000000076 /* Security.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000066 /* Security.framework */;
        }};
        000000000000000000000077 /* AudioToolbox.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000067 /* AudioToolbox.framework */;
        }};
        000000000000000000000078 /* CoreAudio.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000068 /* CoreAudio.framework */;
        }};
        000000000000000000000010 /* Sources */ = {{
            isa = PBXSourcesBuildPhase;
            buildActionMask = 2147483647;
            files = (000000000000000000000050 /* main.m in Sources */);
            runOnlyForDeploymentPostprocessing = 0;
        }};
        000000000000000000000011 /* Frameworks */ = {{
            isa = PBXFrameworksBuildPhase;
            buildActionMask = 2147483647;
            files = (
                000000000000000000000051 /* libacacia_runtime.a in Frameworks */,
                000000000000000000000070 /* Metal.framework in Frameworks */,
                000000000000000000000071 /* QuartzCore.framework in Frameworks */,
                000000000000000000000072 /* UIKit.framework in Frameworks */,
                000000000000000000000073 /* Foundation.framework in Frameworks */,
                000000000000000000000074 /* CoreFoundation.framework in Frameworks */,
                000000000000000000000075 /* CoreGraphics.framework in Frameworks */,
                000000000000000000000076 /* Security.framework in Frameworks */,
                000000000000000000000077 /* AudioToolbox.framework in Frameworks */,
                000000000000000000000078 /* CoreAudio.framework in Frameworks */,
            );
            runOnlyForDeploymentPostprocessing = 0;
        }};
        000000000000000000000012 /* Resources */ = {{
            isa = PBXResourcesBuildPhase;
            buildActionMask = 2147483647;
            files = (
                000000000000000000000052 /* data in Resources */,
                000000000000000000000053 /* scripts in Resources */,
            );
            runOnlyForDeploymentPostprocessing = 0;
        }};
        000000000000000000000020 /* Build configuration list for PBXProject */ = {{
            isa = XCConfigurationList;
            buildConfigurations = (
                000000000000000000000021 /* Debug */,
                000000000000000000000022 /* Release */,
            );
            defaultConfigurationIsVisible = 0;
            defaultConfigurationName = Release;
        }};
        000000000000000000000030 /* Build configuration list for PBXNativeTarget */ = {{
            isa = XCConfigurationList;
            buildConfigurations = (
                000000000000000000000031 /* Debug */,
                000000000000000000000032 /* Release */,
            );
            defaultConfigurationIsVisible = 0;
            defaultConfigurationName = Release;
        }};
        000000000000000000000021 /* Debug */ = {{
            isa = XCBuildConfiguration;
            buildSettings = {{
                SDKROOT = {sdkroot};
            }};
            name = Debug;
        }};
        000000000000000000000022 /* Release */ = {{
            isa = XCBuildConfiguration;
            buildSettings = {{
                SDKROOT = {sdkroot};
            }};
            name = Release;
        }};
        000000000000000000000031 /* Debug */ = {{
            isa = XCBuildConfiguration;
            buildSettings = {{
                CODE_SIGN_STYLE = Automatic;
                INFOPLIST_FILE = App/Info.plist;
                IPHONEOS_DEPLOYMENT_TARGET = 13.0;
                LIBRARY_SEARCH_PATHS = "$(PROJECT_DIR)/Libraries";
                OTHER_LDFLAGS = (
{other_ldflags}
                );
                PRODUCT_BUNDLE_IDENTIFIER = com.acacia.{bundle_id_suffix};
                PRODUCT_NAME = "{app_name}";
                SDKROOT = {sdkroot};
                SUPPORTED_PLATFORMS = {sdkroot};
                TARGETED_DEVICE_FAMILY = "1,2";
            }};
            name = Debug;
        }};
        000000000000000000000032 /* Release */ = {{
            isa = XCBuildConfiguration;
            buildSettings = {{
                CODE_SIGN_STYLE = Automatic;
                INFOPLIST_FILE = App/Info.plist;
                IPHONEOS_DEPLOYMENT_TARGET = 13.0;
                LIBRARY_SEARCH_PATHS = "$(PROJECT_DIR)/Libraries";
                OTHER_LDFLAGS = (
{other_ldflags}
                );
                PRODUCT_BUNDLE_IDENTIFIER = com.acacia.{bundle_id_suffix};
                PRODUCT_NAME = "{app_name}";
                SDKROOT = {sdkroot};
                SUPPORTED_PLATFORMS = {sdkroot};
                TARGETED_DEVICE_FAMILY = "1,2";
            }};
            name = Release;
        }};
    }};
    rootObject = 000000000000000000000001 /* Project object */;
}}
"#,
        app_name = app_name,
        bundle_id_suffix = bundle_id_suffix,
        sdkroot = sdkroot,
        other_ldflags = other_ldflags,
    )
}
