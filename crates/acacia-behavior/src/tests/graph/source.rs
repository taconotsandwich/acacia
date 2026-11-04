use crate::BtNode;

use super::{BehaviorGraph, GraphError, RegionBody, fixture};

const GRAPH: u128 = 0x1000;
const REVISION: u64 = 0x0102_0304_0506_0708;

fn tree_size(node: &BtNode) -> usize {
    1 + node.children().iter().map(tree_size).sum::<usize>()
}

fn write_id(bytes: &mut Vec<u8>, id: u128) {
    bytes.extend_from_slice(&id.to_be_bytes());
}

/// A section for `graph` whose region and member ids count up, with `surplus` members too many in
/// the first region.
fn section(graph: &BehaviorGraph, surplus: usize) -> Vec<u8> {
    let mut body = Vec::new();
    write_id(&mut body, GRAPH);
    body.extend_from_slice(&REVISION.to_le_bytes());
    body.extend_from_slice(&(graph.regions().len() as u32).to_le_bytes());
    for (index, region) in graph.regions().iter().enumerate() {
        write_id(&mut body, (index as u128 + 1) << 32);
        let mut members = match region.body() {
            RegionBody::Fsm(fsm) => fsm.states().len(),
            RegionBody::BehaviorTree(root) => tree_size(root),
        };
        if index == 0 {
            members += surplus;
        }
        body.extend_from_slice(&(members as u32).to_le_bytes());
        for member in 0..members {
            write_id(
                &mut body,
                ((index as u128 + 1) << 32) | (member as u128 + 1),
            );
        }
    }
    let mut bytes = (body.len() as u32).to_le_bytes().to_vec();
    bytes.extend(body);
    bytes
}

fn with_section(section: Vec<u8>) -> Vec<u8> {
    let mut bytes = fixture();
    bytes.extend(section);
    bytes
}

fn fixture_graph() -> BehaviorGraph {
    BehaviorGraph::from_runtime_bytes(&fixture()).expect("compiled graph")
}

#[test]
fn a_graph_built_in_code_has_no_source() {
    assert_eq!(fixture_graph().source(), None);
}

#[test]
fn a_source_section_maps_each_region_and_member_to_its_id() {
    let graph = BehaviorGraph::from_runtime_bytes(&with_section(section(&fixture_graph(), 0)))
        .expect("the section is well formed");

    let source = graph.source().expect("the section was read");
    assert_eq!(source.graph(), GRAPH);
    assert_eq!(source.revision(), REVISION);
    let tree = graph.region_id("Tree").expect("tree region");
    let table = (tree.index() as u128 + 1) << 32;
    assert_eq!(source.region(tree), table);
    assert_eq!(source.node(tree, 0), table | 1);
    assert_eq!(source.node(tree, 2), table | 3);
}

#[test]
fn a_source_table_that_does_not_match_the_regions_is_refused() {
    let bytes = with_section(section(&fixture_graph(), 1));

    assert!(matches!(
        BehaviorGraph::from_runtime_bytes(&bytes),
        Err(GraphError::InvalidDescriptor(_))
    ));
}

#[test]
fn a_source_section_cut_short_or_followed_by_more_bytes_is_refused() {
    let whole = section(&fixture_graph(), 0);

    assert!(
        BehaviorGraph::from_runtime_bytes(&with_section(whole[..whole.len() - 1].to_vec()))
            .is_err()
    );
    for length in 1..4 {
        assert!(
            BehaviorGraph::from_runtime_bytes(&with_section(whole[..length].to_vec())).is_err()
        );
    }
    let mut longer = whole;
    longer.push(0);
    assert!(matches!(
        BehaviorGraph::from_runtime_bytes(&with_section(longer)),
        Err(GraphError::TrailingBytes)
    ));
}
