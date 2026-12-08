use std::ffi::OsString;
use std::path::PathBuf;

use super::parse_trace_args;

#[test]
fn parse_trace_args_handles_trace_flags_and_rejects_invalid_inputs() {
    assert_eq!(parse_trace_args(Vec::<OsString>::new()), Ok(None));
    assert_eq!(
        parse_trace_args(["--trace-out", "/tmp/a.trace"].into_iter().map(OsString::from)),
        Ok(Some(PathBuf::from("/tmp/a.trace")))
    );
    assert_eq!(
        parse_trace_args(["--trace-out=/tmp/b.trace"].into_iter().map(OsString::from)),
        Ok(Some(PathBuf::from("/tmp/b.trace")))
    );
    assert!(parse_trace_args([OsString::from("--trace-out")]).is_err());
    assert!(parse_trace_args([OsString::from("--bogus")]).is_err());
}
