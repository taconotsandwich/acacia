use crate::state::revised::Revised;

/// A value that may not be compared: the test fails if anything reads it to
/// decide equality.
#[derive(Clone, Debug, Default)]
struct Uncomparable;

impl PartialEq for Uncomparable {
    fn eq(&self, _: &Self) -> bool {
        panic!("compared the contents of values with the same revision")
    }
}

#[test]
fn equal_revisions_compare_without_reading_the_values() {
    let saved = Revised::new(Uncomparable);

    assert!(saved.clone() == saved);
    assert!(Revised::<Uncomparable>::default() == Revised::default());
}

#[test]
fn an_edit_takes_a_fresh_revision_and_equal_contents_still_compare_equal() {
    let saved = Revised::new(vec![1]);
    let mut edited = saved.clone();

    edited.push(2);
    assert!(edited != saved);
    edited.pop();
    assert!(edited == saved, "an edit undone by hand matches again");
}

#[test]
fn a_clone_shares_the_value_until_one_of_them_is_edited() {
    let mut list = Revised::new(vec![1]);
    let held = list.clone();
    assert!(std::ptr::eq(&*held, &*list), "a clone copies nothing");

    list.push(2);

    assert_eq!(*held, [1], "the holder keeps what it was handed");
    assert_eq!(*list, [1, 2]);
    assert_ne!(held.revision(), list.revision());
}

#[test]
fn a_reissued_value_is_shared_under_a_revision_of_its_own() {
    let list = Revised::new(vec![1]);

    let reissued = list.reissued();

    assert!(std::ptr::eq(&*reissued, &*list), "reissuing copies nothing");
    assert_ne!(reissued.revision(), list.revision());
    assert_ne!(reissued.revision(), list.reissued().revision());
    assert!(reissued == list);
}

#[test]
fn an_edit_of_a_value_nothing_else_holds_copies_nothing() {
    let mut list = Revised::new(vec![1]);
    let before: *const Vec<i32> = &*list;

    list.push(2);

    assert!(std::ptr::eq(before, &*list));
}
