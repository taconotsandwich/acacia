pub(super) struct BundleResourceReference {
    pub name: String,
    pub path: String,
    pub is_directory: bool,
}

pub(super) fn ios_pbxproj(
    app_name: &str,
    bundle_id_suffix: &str,
    sdkroot: &str,
    deployment_target: &str,
    ldflags: &[String],
    bundle_resources: &[BundleResourceReference],
) -> String {
    // pbxproj array form, one quoted flag per line, so paths with `$(...)` and
    // dotted archive names survive without manual shell quoting.
    let other_ldflags = ldflags
        .iter()
        .map(|flag| format!("                    \"{flag}\","))
        .collect::<Vec<_>>()
        .join("\n");
    let bundle_resource_children = bundle_resources
        .iter()
        .enumerate()
        .map(|(index, _)| {
            format!(
                "                {} /* bundled resource */,",
                resource_file_id(index)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let bundle_resource_file_references = bundle_resources
        .iter()
        .enumerate()
        .map(|(index, resource)| {
            let file_type = if resource.is_directory {
                "folder"
            } else {
                "file"
            };
            format!(
                r#"        {} /* bundled resource */ = {{
            isa = PBXFileReference;
            lastKnownFileType = {file_type};
            name = "{}";
            path = "{}";
            sourceTree = "<group>";
        }};"#,
                resource_file_id(index),
                pbx_escape(&resource.name),
                pbx_escape(&resource.path),
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let bundle_resource_build_files = bundle_resources
        .iter()
        .enumerate()
        .map(|(index, _)| {
            format!(
                r#"        {} /* bundled resource in Resources */ = {{
            isa = PBXBuildFile;
            fileRef = {} /* bundled resource */;
        }};"#,
                resource_build_id(index),
                resource_file_id(index),
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let bundle_resource_phase_entries = bundle_resources
        .iter()
        .enumerate()
        .map(|(index, _)| {
            format!(
                "                {} /* bundled resource in Resources */,",
                resource_build_id(index)
            )
        })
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
                000000000000000000000069 /* AVFAudio.framework */,
                00000000000000000000006A /* CoreMIDI.framework */,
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
{bundle_resource_children}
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
{bundle_resource_file_references}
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
        000000000000000000000069 /* AVFAudio.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = AVFAudio.framework;
            path = System/Library/Frameworks/AVFAudio.framework;
            sourceTree = SDKROOT;
        }};
        00000000000000000000006A /* CoreMIDI.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = CoreMIDI.framework;
            path = System/Library/Frameworks/CoreMIDI.framework;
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
{bundle_resource_build_files}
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
        000000000000000000000079 /* AVFAudio.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000069 /* AVFAudio.framework */;
        }};
        00000000000000000000007A /* CoreMIDI.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 00000000000000000000006A /* CoreMIDI.framework */;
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
                000000000000000000000079 /* AVFAudio.framework in Frameworks */,
                00000000000000000000007A /* CoreMIDI.framework in Frameworks */,
            );
            runOnlyForDeploymentPostprocessing = 0;
        }};
        000000000000000000000012 /* Resources */ = {{
            isa = PBXResourcesBuildPhase;
            buildActionMask = 2147483647;
            files = (
                000000000000000000000052 /* data in Resources */,
                000000000000000000000053 /* scripts in Resources */,
{bundle_resource_phase_entries}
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
                IPHONEOS_DEPLOYMENT_TARGET = {deployment_target};
                LIBRARY_SEARCH_PATHS = (
                    "$(PROJECT_DIR)/Libraries",
                    "$(DEVELOPER_DIR)/Toolchains/XcodeDefault.xctoolchain/usr/lib/swift/$(PLATFORM_NAME)",
                );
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
                IPHONEOS_DEPLOYMENT_TARGET = {deployment_target};
                LIBRARY_SEARCH_PATHS = (
                    "$(PROJECT_DIR)/Libraries",
                    "$(DEVELOPER_DIR)/Toolchains/XcodeDefault.xctoolchain/usr/lib/swift/$(PLATFORM_NAME)",
                );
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
        bundle_resource_children = bundle_resource_children,
        bundle_resource_file_references = bundle_resource_file_references,
        bundle_resource_build_files = bundle_resource_build_files,
        bundle_resource_phase_entries = bundle_resource_phase_entries,
    )
}

fn resource_file_id(index: usize) -> String {
    format!("A1{index:022X}")
}

fn resource_build_id(index: usize) -> String {
    format!("A2{index:022X}")
}

fn pbx_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            _ => escaped.push(character),
        }
    }
    escaped
}
