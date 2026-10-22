// --- Parse tests for new variants ---

#[test]
fn parse_stick_deadzone() {
    let p = Processor::parse("StickDeadzone(0.15, 0.95)").unwrap();
    assert_eq!(
        p,
        Processor::StickDeadzone {
            min: 0.15,
            max: 0.95
        }
    );
}

#[test]
fn parse_normalize() {
    let p = Processor::parse("Normalize").unwrap();
    assert_eq!(p, Processor::Normalize);
}

#[test]
fn parse_invert() {
    let p = Processor::parse("Invert").unwrap();
    assert_eq!(p, Processor::Invert);
}

#[test]
fn parse_invert_vector2() {
    let p = Processor::parse("InvertVector2(true, false)").unwrap();
    assert_eq!(
        p,
        Processor::InvertVector2 {
            invert_x: true,
            invert_y: false
        }
    );
}

#[test]
fn parse_scale_vector2() {
    let p = Processor::parse("ScaleVector2(2.0, 1.5)").unwrap();
    assert_eq!(p, Processor::ScaleVector2 { x: 2.0, y: 1.5 });
}

#[test]
fn parse_normalize_no_parens_needed() {
    let result = Processor::parse("Normalize");
    assert!(result.is_ok());
}

#[test]
fn parse_invert_no_parens_needed() {
    let result = Processor::parse("Invert");
    assert!(result.is_ok());
}

#[test]
fn parse_stick_deadzone_invalid_params() {
    let result = Processor::parse("StickDeadzone(0.15)");
    assert!(matches!(
        result,
        Err(ProcessorParseError::InvalidParameter(_))
    ));
}

#[test]
fn parse_invert_vector2_invalid_params() {
    let result = Processor::parse("InvertVector2(yes, no)");
    assert!(matches!(
        result,
        Err(ProcessorParseError::InvalidParameter(_))
    ));
}
