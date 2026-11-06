use super::*;

fn request() -> TimestampReadback {
    TimestampReadback {
        query_set: QuerySetHandle::PLACEHOLDER,
        range: 1..4,
        after: SubmissionId::new(3).unwrap(),
    }
}

fn descriptor() -> QuerySetDescriptor {
    QuerySetDescriptor {
        label: None,
        ty: QueryType::Timestamp,
        count: 4,
    }
}

#[test]
fn accepts_subranges_through_the_last_query_and_already_submitted_work() {
    let request = request();
    assert!(request.validate(&descriptor(), Some(request.after)).is_ok());
    assert!(
        request
            .validate(&descriptor(), SubmissionId::new(5))
            .is_ok()
    );
}

#[test]
fn rejects_empty_reversed_and_out_of_bounds_ranges() {
    for (start, end) in [(0, 0), (4, 4), (3, 2), (0, 5), (u32::MAX, u32::MAX)] {
        let request = TimestampReadback {
            range: start..end,
            ..request()
        };
        assert!(matches!(
            request.validate(&descriptor(), Some(request.after)),
            Err(RhiError::InvalidDescriptor { .. })
        ));
    }
}

#[test]
fn rejects_occlusion_and_unsubmitted_work() {
    let request = request();
    let occlusion = QuerySetDescriptor {
        ty: QueryType::Occlusion,
        ..descriptor()
    };
    assert!(request.validate(&occlusion, Some(request.after)).is_err());
    assert!(request.validate(&descriptor(), None).is_err());
    assert!(
        request
            .validate(&descriptor(), SubmissionId::new(2))
            .is_err()
    );
}
