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
    assert_eq!(request.error(), None);
    assert_eq!(request.get_data(), Ok(vec![1, 2, 3]));
    let mut out = vec![9; 5];
    assert_eq!(request.get_data_into(&mut out), Ok(3));
    assert_eq!(out, [1, 2, 3]);
}

#[test]
fn a_pending_or_failed_request_says_why_it_has_no_bytes_and_leaves_the_vector() {
    for (status, error, reason) in [
        (ReadbackStatus::Pending, None, ReadbackError::NotReady),
        (
            ReadbackStatus::Failed(ReadbackError::WorkerUnavailable),
            Some(ReadbackError::WorkerUnavailable),
            ReadbackError::WorkerUnavailable,
        ),
    ] {
        let request = request(status, Some(vec![1, 2, 3]));

        assert!(!request.done());
        assert_eq!(request.error(), error);
        assert_eq!(request.get_data(), Err(reason));
        let mut out = vec![9; 5];
        assert_eq!(request.get_data_into(&mut out), Err(reason));
        assert_eq!(out, [9; 5]);
    }
}

#[test]
fn a_texture_readback_says_what_about_the_texture_it_cannot_read() {
    use crate::texture_format::TextureFormat;

    let mut textures = RuntimeRenderTextureRegistry::new();
    let mut check = |width, height, format, samples| {
        let handle = textures.create_checked(width, height, format, samples).unwrap();
        check_texture_readback(textures.get(handle).unwrap())
    };

    assert_eq!(check(3, 2, TextureFormat::Rgba16Float, 1), Ok(48));
    assert_eq!(
        check(3, 2, TextureFormat::Rgba8UnormSrgb, 4),
        Err(ReadbackError::MultisampledTexture)
    );

    let handle = textures.create(4, 4, TextureFormat::Rgba8UnormSrgb).unwrap();
    let entry = textures.get_mut(handle).unwrap();
    (entry.width, entry.height) = (32768, 32768);
    assert_eq!(check_texture_readback(entry), Err(ReadbackError::UnsupportedSize));
}
