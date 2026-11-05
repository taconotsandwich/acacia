use super::*;

fn parsed(yaml: &str) -> TypeFile {
    serde_saphyr::from_str(yaml).expect("parse YAML")
}

/// A type's file: `namespace`, the type's id and display name, and member items.
fn type_file(namespace: &str, uid: &str, display: &str, kind: &str, rest: &str) -> String {
    format!(
        "### YamlMime:ManagedReference
items:
- uid: {namespace}.{uid}
  id: {uid}
  name: {display}
  fullName: {namespace}.{display}
  type: {kind}
  namespace: {namespace}
  syntax:
    content: public {kind} {display}
{rest}"
    )
}

fn member(uid: &str, id: &str, kind: &str, extra: &str) -> String {
    format!(
        "- uid: {uid}
  id: '{id}'
  name: '{id}'
  fullName: '{uid}'
  type: {kind}
  namespace: A
{extra}  syntax:
    content: sig {id}
"
    )
}

fn one_entry(yaml: &str) -> Entry {
    let mut entries = entries(vec![parsed(yaml)]);
    assert_eq!(entries.len(), 1);
    entries.remove(0)
}

fn outline(entry: &Entry) -> Vec<(String, Vec<String>)> {
    entry
        .content
        .sections
        .iter()
        .filter(|section| !section.members.is_empty())
        .map(|section| {
            let anchors = section.members.iter().map(|m| m.anchor.clone()).collect();
            (section.heading.clone(), anchors)
        })
        .collect()
}

#[test]
fn interop_types_are_internal_and_the_public_ffi_type_is_not() {
    for name in [
        "AcaciaWovenFieldsAttribute",
        "NativeMethods",
        "LayoutHashes",
        "StatusCode",
        "FfiCallMode",
        "FfiGeneric`1",
        "NativeMethods.Inner",
        "Outer.NativeMethods",
    ] {
        assert!(is_internal(name), "{name} should be internal");
    }
    for name in [
        "FfiRenderMode",
        "Transform",
        "NativeMethodsHelper",
        "Outer`1.Inner",
    ] {
        assert!(!is_internal(name), "{name} should be public");
    }
}

#[test]
fn page_paths_replace_arity_ticks_and_keep_nesting() {
    let entry = one_entry(&type_file(
        "Acacia.Engine.Collections",
        "RingBuffer`1.Enumerator",
        "RingBuffer<T>.Enumerator",
        "Struct",
        "",
    ));
    assert_eq!(entry.group, "Acacia.Engine.Collections");
    assert_eq!(entry.name, "RingBuffer<T>.Enumerator");
    assert_eq!(entry.kind, "struct");
    assert_eq!(
        entry.path,
        "Acacia.Engine.Collections.RingBuffer<T>.Enumerator"
    );
    assert_eq!(
        entry.page,
        "api/csharp/Acacia.Engine.Collections/RingBuffer-1.Enumerator.md"
    );
}

#[test]
fn same_name_with_another_arity_gets_another_page() {
    assert_ne!(
        one_entry(&type_file("A", "Foo", "Foo", "Class", "")).page,
        one_entry(&type_file("A", "Foo`1", "Foo<T>", "Class", "")).page
    );
}

#[test]
fn the_global_namespace_has_a_group_of_its_own() {
    let entry = one_entry(
        "items:
- uid: Program
  id: Program
  name: Program
  fullName: Program
  type: Class
",
    );
    assert_eq!(entry.group, "global");
    assert_eq!(entry.path, "Program");
    assert_eq!(entry.page, "api/csharp/global/Program.md");
}

#[test]
fn namespaces_and_internal_types_get_no_page() {
    let namespace = "items:
- uid: A
  id: A
  name: A
  fullName: A
  type: Namespace
";
    let internal = type_file("A", "NativeMethods", "NativeMethods", "Class", "");
    assert!(entries(vec![parsed(namespace), parsed(&internal)]).is_empty());
}

#[test]
fn members_sit_in_their_sections_and_overloads_get_their_own_anchors() {
    let members = [
        member("A.B.Run", "Run", "Method", ""),
        member("A.B.Run(System.Int32)", "Run(System.Int32)", "Method", ""),
        member("A.B.op_Add(A.B)", "op_Add(A.B)", "Operator", ""),
        member("A.B.Speed", "Speed", "Field", ""),
        member("A.B.Size", "Size", "Property", ""),
        member("A.B.Hit", "Hit", "Event", ""),
        member("A.B.#ctor", "#ctor", "Constructor", ""),
    ]
    .concat();
    let entry = one_entry(&type_file("A", "B", "B", "Class", &members));
    let expected: [(&str, &[&str]); 6] = [
        ("Constructors", &["ctor.-ctor"]),
        ("Fields", &["field.Speed"]),
        ("Properties", &["prop.Size"]),
        ("Events", &["event.Hit"]),
        ("Methods", &["method.Run", "method.Run-1"]),
        ("Operators", &["op.op_Add"]),
    ];
    let expected: Vec<(String, Vec<String>)> = expected
        .iter()
        .map(|(heading, anchors)| {
            let anchors = anchors.iter().map(ToString::to_string).collect();
            (heading.to_string(), anchors)
        })
        .collect();
    assert_eq!(outline(&entry), expected);
    let run = &entry.content.sections[5].members[1];
    assert_eq!(run.label, "Run(System.Int32)");
    assert_eq!(run.signature, "sig Run(System.Int32)");
}

#[test]
fn an_enums_fields_are_its_values() {
    let members = member("A.E.One", "One", "Field", "");
    let entry = one_entry(&type_file("A", "E", "E", "Enum", &members));
    assert_eq!(
        outline(&entry),
        [("Values".to_string(), vec!["value.One".to_string()])]
    );
}

#[test]
fn a_member_name_yaml_could_read_as_something_else_is_still_a_name() {
    let file = parsed(
        "items:
- uid: A.B
  id: B
  name: =
  fullName: 'null'
  type: Class
references:
- uid: C
  name: true
- uid: D
",
    );
    assert_eq!(file.items[0].name, "=");
    assert_eq!(file.items[0].full_name, "null");
    assert_eq!(file.references[0].name.as_deref(), Some("true"));
    assert_eq!(file.references[1].name, None);
}

fn doc_links() -> Links {
    let mut links = Links::default();
    links.urls.insert(
        "A.B`1.Run(System.Int32)".to_string(),
        "site-root:/b.html#method.Run".to_string(),
    );
    links.names.insert(
        "A.B`1.Run(System.Int32)".to_string(),
        "Run(int)".to_string(),
    );
    links
        .names
        .insert("System.List`1".to_string(), "List<T>".to_string());
    links
}

#[test]
fn a_doc_link_goes_to_its_page_or_shows_as_code() {
    let links = doc_links();
    for (text, expected) in [
        (
            r#"See <xref href="A.B%601.Run(System.Int32)" data-throw-if-not-resolved="false"></xref>."#,
            r#"See <a href="site-root:/b.html#method.Run"><code>Run(int)</code></a>."#,
        ),
        (
            r#"A <xref href="System.List%601" data-throw-if-not-resolved="false"></xref> b"#,
            "A <code>List&lt;T&gt;</code> b",
        ),
        (
            r#"<xref href="A.B.Gone(System.Single)" data-throw-if-not-resolved="false"></xref>"#,
            "<code>Gone</code>",
        ),
        ("<code>nothing</code> to do", "<code>nothing</code> to do"),
        (r#"<xref href="cut short"#, r#"<xref href="cut short"#),
    ] {
        assert_eq!(links.with_links(text), expected, "{text}");
    }
}

#[test]
fn an_href_is_decoded_only_where_it_is_escaped() {
    for (href, expected) in [
        ("A%601", "A`1"),
        ("A(B%2cC)", "A(B,C)"),
        ("A%7bT%7d", "A{T}"),
        ("100%", "100%"),
        ("A%zz", "A%zz"),
        ("Plain", "Plain"),
    ] {
        assert_eq!(percent_decoded(href), expected);
    }
}

#[test]
fn doc_text_holds_what_has_something_to_say() {
    let extra = "  summary: Runs <code>it</code>.
  remarks: Mind *this*.
  example:
  - <pre><code>a

    b</code></pre>
  exceptions:
  - type: System.Exception
    description: When late.
";
    let mut yaml = member(
        "A.B.Run(T,System.Int32)",
        "Run(T,System.Int32)",
        "Method",
        extra,
    );
    yaml.push_str(
        "    typeParameters:
    - id: T
      description: The kind.
    parameters:
    - id: quiet
      type: System.Int32
    - id: count
      type: System.Int32
      description: How many.
    return:
      type: System.Int32
      description: The total.
",
    );
    let entry = one_entry(&type_file("A", "B", "B", "Class", &yaml));
    let docs = &entry.content.sections[5].members[0].docs;
    for part in [
        "<div class=\"doc-text\">\nRuns <code>it</code>.\n</div>",
        "Mind *this*.",
        "<strong>Type parameters</strong>",
        "<li><code>T</code>: The kind.</li>",
        "<li><code>count</code>: How many.</li>",
        "<strong>Returns</strong></p>\nThe total.",
        "<li><code>Exception</code>: When late.</li>",
        "<strong>Example</strong>",
    ] {
        assert!(docs.contains(part), "{part} is missing from {docs}");
    }
    assert!(!docs.contains("quiet"), "{docs}");
}

#[test]
fn a_type_with_nothing_to_say_has_no_doc_text() {
    let entry = one_entry(&type_file("A", "B", "B", "Class", ""));
    assert_eq!(entry.content.docs, "");
    assert_eq!(entry.content.signature, "public Class B");
}

#[test]
fn a_blank_line_in_a_code_example_does_not_end_the_html_block() {
    let block = html_block("<pre><code>a\n\n   \nb</code></pre>\n");
    assert_eq!(
        block,
        "<div class=\"doc-text\">\n<pre><code>a\n&#10;\nb</code></pre>\n</div>"
    );
    assert!(block.lines().all(|line| !line.trim().is_empty()));
}

#[test]
fn the_weavers_hook_gets_no_member() {
    let members = [
        member(
            "A.B.WovenScriptLayoutId",
            "WovenScriptLayoutId",
            "Property",
            "",
        ),
        member(
            "A.B.get_WovenScriptLayoutId",
            "get_WovenScriptLayoutId",
            "Method",
            "",
        ),
        member("A.B.Run", "Run", "Method", ""),
    ]
    .concat();
    let entry = one_entry(&type_file("A", "B", "B", "Class", &members));
    assert_eq!(
        outline(&entry),
        vec![("Methods".to_string(), vec!["method.Run".to_string()])]
    );
}

#[test]
fn what_the_compiler_adds_to_a_record_gets_no_member() {
    let members = [
        member("A.B.EqualityContract", "EqualityContract", "Property", ""),
        member(
            "A.B.PrintMembers(System.Text.StringBuilder)",
            "PrintMembers(System.Text.StringBuilder)",
            "Method",
            "",
        ),
        member(
            "A.B.Deconstruct(System.Int32@)",
            "Deconstruct(System.Int32@)",
            "Method",
            "",
        ),
    ]
    .concat();
    let entry = one_entry(&type_file("A", "B", "B", "Class", &members));
    assert_eq!(
        outline(&entry),
        vec![(
            "Methods".to_string(),
            vec!["method.Deconstruct".to_string()]
        )]
    );
}

#[test]
fn a_hidden_name_only_hides_that_exact_member() {
    let members = member("A.B.PrintMembersTwice", "PrintMembersTwice", "Method", "");
    let entry = one_entry(&type_file("A", "B", "B", "Class", &members));
    assert_eq!(
        outline(&entry),
        vec![(
            "Methods".to_string(),
            vec!["method.PrintMembersTwice".to_string()]
        )]
    );
}

#[test]
fn a_delegate_is_its_signature() {
    let members = [
        member("A.B.#ctor", "#ctor", "Constructor", ""),
        member("A.B.Invoke", "Invoke", "Method", ""),
        member("A.B.BeginInvoke", "BeginInvoke", "Method", ""),
        member("A.B.EndInvoke", "EndInvoke", "Method", ""),
    ]
    .concat();
    let entry = one_entry(&type_file("A", "B", "B", "Delegate", &members));
    assert!(outline(&entry).is_empty());
    assert_eq!(entry.content.signature, "public Delegate B");
}

#[test]
fn a_signature_keeps_a_types_attributes_but_not_the_weavers() {
    let entry = one_entry(
        "items:
- uid: A.B
  id: B
  name: B
  fullName: A.B
  type: Class
  namespace: A
  syntax:
    content: |-
      [AcaciaWovenFields(1, 2, \"1:Priority:0:4:1\")]
      [Icon(\"editor:film\")]
      public class B
",
    );
    assert_eq!(
        entry.content.signature,
        "[Icon(\"editor:film\")]\npublic class B"
    );
}

#[test]
fn a_types_lists_use_the_names_docfx_gives() {
    let yaml = "items:
- uid: A.B
  id: B
  name: B
  fullName: A.B
  type: Class
  namespace: A
  inheritance:
  - System.Object
  implements:
  - A.I
  derivedClasses:
  - A.C
references:
- uid: System.Object
  name: object
- uid: A.I
  name: I
- uid: A.C
";
    let lists = one_entry(yaml).content.lists;
    let names: Vec<(&str, &[String])> = lists
        .iter()
        .map(|list| (list.heading.as_str(), list.names.as_slice()))
        .collect();
    assert_eq!(
        names,
        [
            ("Inherits", ["object".to_string()].as_slice()),
            ("Implements", ["I".to_string()].as_slice()),
            ("Derived classes", ["C".to_string()].as_slice()),
        ]
    );
}
