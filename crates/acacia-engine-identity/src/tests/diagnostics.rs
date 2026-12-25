use std::{
    io::{self, Write},
    string::String,
    sync::{Arc, Mutex},
    vec::Vec,
};

use crate::{EngineBuildIdentity, compiled, report_runtime};

#[derive(Clone)]
struct LogOutput(Arc<Mutex<Vec<u8>>>);

impl Write for LogOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn reports_binary_identity_and_diagnoses_content_from_another_build() {
    let output = LogOutput(Arc::new(Mutex::new(Vec::new())));
    let writer = output.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let foreign = EngineBuildIdentity::new("0.0.0".into(), "a".repeat(40), true).unwrap();
    acacia_tracing_test_support::with_subscriber(subscriber, || {
        report_runtime(&compiled());
        report_runtime(&foreign);
    });
    let log = String::from_utf8(output.0.lock().unwrap().clone()).unwrap();
    assert_eq!(log.matches("Acacia engine:").count(), 2);
    assert!(log.contains(&std::format!("Acacia engine: {}", compiled())));
    assert_eq!(log.matches("differs from runtime engine").count(), 1);
    assert!(log.contains("0.0.0 (aaaaaaaaaaaa, dirty)"));
}
