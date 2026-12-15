use crate::{InputResource, injection::PendingInput};

use super::{InputControlValidationError, validate_pointer};

#[test]
fn finite_pointer_coordinates_cannot_overflow_queued_movement() {
    let mut pending = PendingInput::default();
    pending.queue_pointer_held([f32::MAX, 0.0], &[]);
    let error = validate_pointer(&pending, None, [-f32::MAX, 0.0]).unwrap_err();
    assert_eq!(
        error,
        InputControlValidationError::NonFiniteCoordinates {
            label: "pointer movement".to_owned()
        }
    );
    assert!(error.to_string().contains("pointer movement"), "{error}");
    assert_eq!(pending.pointer_position(), Some([f32::MAX, 0.0]));
}

#[test]
fn finite_pointer_coordinates_cannot_overflow_the_runtime_delta() {
    let pending = PendingInput::default();
    let mut input = InputResource::new();
    input.raw_state.mouse.position = [0.0, f32::MAX];
    let error = validate_pointer(&pending, Some(&input), [0.0, -f32::MAX]).unwrap_err();
    assert_eq!(
        error,
        InputControlValidationError::NonFiniteCoordinates {
            label: "pointer delta".to_owned()
        }
    );
    assert!(error.to_string().contains("pointer delta"), "{error}");
    assert_eq!(input.raw_state.mouse.position, [0.0, f32::MAX]);
}
