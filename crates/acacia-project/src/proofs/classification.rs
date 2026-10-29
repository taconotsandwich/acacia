use super::*;

fn rename_round_trip(original: &str, replacement: &str) -> bool {
    let mut used = Vec::new();
    let renamed = renamed_membership(Some(original), &mut used, "A", "C").unwrap();
    let unrelated = renamed_membership(Some("AB"), &mut used, "A", "C").unwrap();
    let forward = renamed == replacement && unrelated == "AB" && used == [replacement, "AB"];
    let mut reversed = Vec::new();
    let restored = renamed_membership(Some(&renamed), &mut reversed, "C", "A").unwrap();
    let restored_unrelated = renamed_membership(Some(&unrelated), &mut reversed, "C", "A").unwrap();
    forward && restored == original && restored_unrelated == "AB" && reversed == [original, "AB"]
}

#[kani::proof]
#[kani::unwind(5)]
fn exact_membership_rename_and_reverse() {
    assert!(rename_round_trip("A", "C"));
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(5)]
fn descendant_membership_rename_and_reverse() {
    assert!(rename_round_trip("A.B", "C.B"));
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(3)]
fn rejected_tag_edits() {
    let duplicate: bool = kani::any();
    let mut used = vec![String::from("B")];
    assert!(
        renamed_membership(Some("A"), &mut used, "A", if duplicate { "B" } else { "" }).is_err()
    );
    assert_eq!(used.len(), 1);
    assert_eq!(used[0], "B");
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(3)]
fn non_string_membership_rejected() {
    let mut used = vec![String::from("A")];
    assert!(renamed_membership(None, &mut used, "A", "B").is_err());
    assert_eq!(used.len(), 1);
    assert_eq!(used[0], "A");
    kani::cover!(true, "proof input is reachable");
}
