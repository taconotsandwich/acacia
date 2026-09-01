/// Hardened-runtime entitlements required by a process hosting CoreCLR on macOS.
///
/// `allow-jit` permits CoreCLR's JIT compiler, `allow-unsigned-executable-memory`
/// covers runtime-generated executable pages, and `disable-library-validation`
/// permits framework-dependent development builds to load the pinned external
/// `hostfxr` selected by the Acacia toolchain.
pub const CORECLR_HARDENED_RUNTIME_ENTITLEMENTS: [&str; 3] = [
    "com.apple.security.cs.allow-jit",
    "com.apple.security.cs.allow-unsigned-executable-memory",
    "com.apple.security.cs.disable-library-validation",
];

pub fn coreclr_hardened_runtime_entitlements_xml() -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
"#,
    );
    for key in CORECLR_HARDENED_RUNTIME_ENTITLEMENTS {
        xml.push_str("\t<key>");
        xml.push_str(key);
        xml.push_str("</key>\n\t<true/>\n");
    }
    xml.push_str("</dict>\n</plist>\n");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_coreclr_entitlements_contain_every_required_key() {
        let xml = coreclr_hardened_runtime_entitlements_xml();
        for key in CORECLR_HARDENED_RUNTIME_ENTITLEMENTS {
            assert!(xml.contains(&format!("<key>{key}</key>\n\t<true/>")));
        }
    }
}
