use super::*;
use crate::test_helpers::backend::Fixture;

fn request(status: ReadbackStatus, data: Option<Vec<u8>>) -> GpuReadbackRequest {
    let mut entry = ReadbackEntry::pending();
    entry.status = status;
    entry.data = data;
    GpuReadbackRequest {
        shared: Arc::new(Mutex::new(SharedReadback {
            gpu: Some(Fixture::new().gpu),
            entry,
        })),
    }
}

#[test]
fn a_done_request_yields_its_bytes_in_both_forms() {
    let request = request(ReadbackStatus::Done, Some(vec![1, 2, 3]));

    assert!(request.done());
    assert!(!request.has_error());
    assert_eq!(
        request.get_data().map(Iterator::collect::<Vec<u8>>),
        Some(vec![1, 2, 3])
    );
    let mut out = vec![9; 5];
    assert!(request.get_data_into(&mut out));
    assert_eq!(out, [1, 2, 3]);
}

#[test]
fn a_pending_or_failed_request_yields_nothing_and_empties_the_vector() {
    for (status, error) in [(ReadbackStatus::Pending, false), (ReadbackStatus::Error, true)] {
        let request = request(status, Some(vec![1, 2, 3]));

        assert!(!request.done());
        assert_eq!(request.has_error(), error);
        assert!(request.get_data().is_none());
        let mut out = vec![9; 5];
        assert!(!request.get_data_into(&mut out));
        assert!(out.is_empty(), "{status:?} leaves the vector empty");
    }
}
