use super::*;

#[test]
fn resize_encoder_error_matches_only_encoder_prefixes() {
    assert!(is_resize_encoder_error("open libsvtav1 encoder: unsupported"));
    assert!(is_resize_encoder_error("send AV1 frame: invalid"));
    assert!(!is_resize_encoder_error("write output file: permission denied"));
}
