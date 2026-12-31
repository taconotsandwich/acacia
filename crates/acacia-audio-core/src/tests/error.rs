use super::*;

#[test]
fn a_graph_error_becomes_an_invalid_graph_that_keeps_its_whole_text() {
    for (node, pin, text) in [
        (Some(3), Some("in"), "source graph node 3 pin 'in': not connected"),
        (Some(3), None, "source graph node 3: not connected"),
        (None, Some("left"), "source graph output 'left': not connected"),
        (None, None, "source graph definition: not connected"),
    ] {
        let graph = GraphError::new(node, pin, "not connected");
        assert_eq!(graph.to_string(), text);
        let error = AudioError::from(graph);
        assert!(matches!(&error, AudioError::InvalidGraph(message) if message == text));
        assert_eq!(error.to_string(), text);
    }
}
