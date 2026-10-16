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
