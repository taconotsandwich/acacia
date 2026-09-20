use super::*;

#[test]
fn hosting_strings_encode_unicode_and_terminate_for_the_target_abi() {
    let text = "C:/遊戲/音樂𝄞/GameAssembly.dll";
    let path = HostString::from_path(Path::new(text));
    let symbol = HostString::new(text);
    #[cfg(windows)]
    {
        let expected: Vec<u16> = text.encode_utf16().chain([0]).collect();
        assert_eq!(path.value, expected);
        assert_eq!(symbol.value, expected);
    }
    #[cfg(not(windows))]
    {
        let expected = [text.as_bytes(), &[0]].concat();
        assert_eq!(path.value.as_bytes_with_nul(), expected);
        assert_eq!(symbol.value.as_bytes_with_nul(), expected);
    }
}

#[cfg(windows)]
#[test]
fn windows_paths_preserve_unpaired_surrogates() {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    let path = OsString::from_wide(&[0x43, 0x3a, 0x5c, 0xd800]);
    let encoded = HostString::from_path(Path::new(&path));
    assert_eq!(encoded.value, [0x43, 0x3a, 0x5c, 0xd800, 0]);
}

#[cfg(unix)]
#[test]
fn unix_paths_preserve_non_utf8_bytes() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let path = OsString::from_vec(b"/tmp/game-\xff.dll".to_vec());
    let encoded = HostString::from_path(Path::new(&path));
    assert_eq!(encoded.value.as_bytes_with_nul(), b"/tmp/game-\xff.dll\0");
}

#[test]
#[should_panic(expected = "hosting strings must not contain nulls")]
fn hosting_strings_reject_embedded_nuls() {
    HostString::new("Game\0Assembly");
}
