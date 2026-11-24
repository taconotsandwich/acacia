
use super::*;

#[test]
fn domain_errors_survive_reentry_without_leaking_into_success_or_panics() {
    let result = boundary(|| {
        let outer = status(TweenError::InitializationMismatch);
        assert_eq!(
            boundary(|| status(TweenError::TypeMismatch)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_tween_last_error(), TweenError::TypeMismatch as u8);
        assert_eq!(boundary(|| StatusCode::Ok), StatusCode::Ok);
        assert_eq!(acacia_tween_last_error(), 255);
        outer
    });
    assert_eq!(result, StatusCode::InvalidArgument);
    assert_eq!(
        acacia_tween_last_error(),
        TweenError::InitializationMismatch as u8
    );
    assert_eq!(
        boundary(|| {
            status(TweenError::InvalidTime);
            panic!("bridge failure");
        }),
        StatusCode::InternalError
    );
    assert_eq!(acacia_tween_last_error(), 255);
    assert_eq!(
        boundary(|| status(TweenError::CapacityExceeded)),
        StatusCode::PoolFull
    );
    assert_eq!(
        acacia_tween_last_error(),
        TweenError::CapacityExceeded as u8
    );
}

#[test]
fn error_detail_is_local_to_the_calling_thread() {
    boundary(|| status(TweenError::InvalidTime));
    std::thread::spawn(|| {
        assert_eq!(acacia_tween_last_error(), 255);
        boundary(|| status(TweenError::MissingBinding));
        assert_eq!(acacia_tween_last_error(), TweenError::MissingBinding as u8);
    })
    .join()
    .unwrap();
    assert_eq!(acacia_tween_last_error(), TweenError::InvalidTime as u8);
}
