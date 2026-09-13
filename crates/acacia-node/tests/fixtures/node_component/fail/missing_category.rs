use acacia_node::NodeComponent;

#[derive(NodeComponent)]
#[node_component(key = "diagnostics.missing-category")]
struct Invalid {
    value: f32,
}

fn main() {}
