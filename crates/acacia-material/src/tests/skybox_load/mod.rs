use super::*;
use acacia_image::ImageFormat;

fn rgba_face(width: u32, height: u32) -> Texture {
    Texture {
        width,
        height,
        format: ImageFormat::Rgba8,
        data: vec![0u8; (width * height * 4) as usize],
        mips: Vec::new(),
    }
}

#[test]
fn validate_accepts_matching_square_faces() {
    let faces: Vec<_> = (0..6).map(|_| rgba_face(4, 4)).collect();
    let refs: Vec<&Texture> = faces.iter().collect();
    assert!(validate_cubemap_faces(&refs).is_ok());
}

#[test]
fn validate_rejects_non_square_face() {
    let mut faces: Vec<_> = (0..6).map(|_| rgba_face(4, 4)).collect();
    faces[2] = rgba_face(4, 8);
    let refs: Vec<&Texture> = faces.iter().collect();
    let err = validate_cubemap_faces(&refs).unwrap_err();
    assert!(err.contains("must be square"), "{err}");
}

#[test]
fn validate_rejects_size_mismatch() {
    let mut faces: Vec<_> = (0..6).map(|_| rgba_face(4, 4)).collect();
    faces[5] = rgba_face(8, 8);
    let refs: Vec<&Texture> = faces.iter().collect();
    let err = validate_cubemap_faces(&refs).unwrap_err();
    assert!(err.contains("all faces must match"), "{err}");
}

#[test]
fn validate_rejects_format_mismatch() {
    let mut faces: Vec<_> = (0..6).map(|_| rgba_face(4, 4)).collect();
    faces[1].format = ImageFormat::Bc7;
    faces[1].data = vec![0u8; 16];
    let refs: Vec<&Texture> = faces.iter().collect();
    let err = validate_cubemap_faces(&refs).unwrap_err();
    assert!(err.contains("format"), "{err}");
}

#[test]
fn config_equality_drives_change_detection() {
    let a = SkyboxCubemapConfig {
        faces: std::array::from_fn(|i| format!("face{i}")),
        intensity: 1.0,
    };
    let mut b = a.clone();
    assert_eq!(a, b);
    b.intensity = 2.0;
    assert_ne!(a, b);
}
