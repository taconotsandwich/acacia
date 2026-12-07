use super::*;

#[test]
fn a_fields_docs_are_repeated_for_the_property_the_weaver_makes_of_it() {
    let xml = r#"<members>
        <member name="F:A.B.Speed">
            <summary>How fast.</summary>
        </member>
        <member name="M:A.B.Run">
            <summary>Runs.</summary>
        </member>
    </members>"#;
    let patched = with_woven_fields(xml);
    assert!(patched.contains(
        r#"<member name="F:A.B.Speed">
            <summary>How fast.</summary>
        </member>
<member name="P:A.B.Speed">
            <summary>How fast.</summary>
        </member>"#
    ));
    assert_eq!(patched.matches(r#"name="M:A.B.Run""#).count(), 1);
    assert!(patched.ends_with("</members>"));
}

#[test]
fn xml_without_fields_is_left_as_it_is() {
    let xml = r#"<member name="M:A.Run"><summary>Runs.</summary></member>"#;
    assert_eq!(with_woven_fields(xml), xml);
}

#[test]
fn docfx_config_targets_the_player_assembly_in_flattened_api() {
    assert_eq!(
        docfx_config(),
        serde_json::json!({
            "metadata": [{
                "src": [{ "src": "input", "files": [format!("{ASSEMBLY}.dll")] }],
                "dest": "api",
                "memberLayout": "samePage",
                "namespaceLayout": "flattened",
            }],
        })
    );
}
