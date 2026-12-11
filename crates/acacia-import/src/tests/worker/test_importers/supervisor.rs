use super::*;

/// The command a supervisor probe source holding `command` reads as.
fn read_command(command: &str) -> Result<SupervisorCommand, String> {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("probe.supervisor");
    fs::write(&source, command).unwrap();
    SupervisorCommand::read(source.to_str().unwrap()).map_err(|error| error.to_string())
}

#[test]
fn a_barrier_takes_any_delay_up_to_the_cap_and_refuses_a_longer_one() {
    for delay in [0, 250, MAX_SLEEP_MILLIS] {
        let Ok(SupervisorCommand::Barrier { peer, delay_millis }) =
            read_command(&format!("barrier:peer.supervisor:{delay}"))
        else {
            panic!("barrier delay {delay} must read as a barrier");
        };
        assert_eq!(peer, "peer.supervisor");
        assert_eq!(delay_millis, delay);
    }
    let error = read_command(&format!("barrier:peer.supervisor:{}", MAX_SLEEP_MILLIS + 1))
        .err()
        .expect("a delay over the cap must be refused");
    assert!(error.contains("must not exceed"), "{error}");
}
