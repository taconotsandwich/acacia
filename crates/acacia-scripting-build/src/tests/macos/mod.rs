use super::*;

#[test]
fn generated_coreclr_entitlements_contain_every_required_key() {
    let xml = coreclr_hardened_runtime_entitlements_xml();
    for key in CORECLR_HARDENED_RUNTIME_ENTITLEMENTS {
        assert!(xml.contains(&format!("<key>{key}</key>\n\t<true/>")));
    }
}
