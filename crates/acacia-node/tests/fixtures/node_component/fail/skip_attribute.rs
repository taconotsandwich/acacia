use acacia_node::NodeComponent;

#[derive(NodeComponent)]
#[node_component(key = "diagnostics.field", category = Physics)]
struct Invalid {
    #[node_component(skip, attribute = "range")]
    value: f32,
}

fn main() {}
