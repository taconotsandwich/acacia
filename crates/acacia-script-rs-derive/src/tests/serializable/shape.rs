use super::{nested_list, written};

fn ty(source: &str) -> syn::Type {
    syn::parse_str(source).expect("type")
}

#[test]
fn a_list_inside_a_list_is_found_where_it_sits() {
    assert_eq!(nested_list(&ty("Vec<Vec<i32>>")), Some(String::from("Vec<Vec<i32>>")));
    assert_eq!(
        nested_list(&ty("Vec<Option<[u8; 4]>>")),
        Some(String::from("Vec<Option<[u8; 4]>>"))
    );
    assert_eq!(
        nested_list(&ty("BTreeMap<String, Vec<Vec<f32>>>")),
        Some(String::from("Vec<Vec<f32>>"))
    );
    assert_eq!(
        nested_list(&ty("Option<Vec<Box<Vec<i32>>>>")),
        Some(String::from("Vec<Box<Vec<i32>>>"))
    );
    assert_eq!(
        nested_list(&ty("Vec<(Vec<i32>)>")),
        Some(String::from("Vec<(Vec<i32>)>"))
    );
    assert_eq!(
        nested_list(&ty("(i32, Vec<Vec<i32>>)")),
        Some(String::from("Vec<Vec<i32>>"))
    );
}

#[test]
fn other_nesting_is_left_to_the_codecs() {
    assert_eq!(nested_list(&ty("Vec<BTreeMap<String, Vec<i32>>>")), None);
    assert_eq!(nested_list(&ty("Vec<Option<i32>>")), None);
    assert_eq!(nested_list(&ty("BTreeMap<String, Vec<i32>>")), None);
}

#[test]
fn written_types_drop_the_token_spacing() {
    assert_eq!(
        written(&ty("std::collections::BTreeMap<String, Vec<i32>>")),
        "std::collections::BTreeMap<String, Vec<i32>>"
    );
    assert_eq!(written(&ty("[Vec<u8>; 2]")), "[Vec<u8>; 2]");
}
