
use super::*;

#[test]
fn host_triple_is_exact_and_single() {
    let output = ProbeCommandOutput {
        success: true,
        stdout: b"rustc 1.90.0\nhost: aarch64-apple-darwin\nLLVM version: 20\n".to_vec(),
        stderr: Vec::new(),
    };
    assert_eq!(rustc_host_triple(&output).unwrap(), "aarch64-apple-darwin");

    let duplicate = ProbeCommandOutput {
        success: true,
        stdout: b"host: first\nhost: second\n".to_vec(),
        stderr: Vec::new(),
    };
    assert!(rustc_host_triple(&duplicate).is_err());
}
