use acacia_node::NodeComponent;

#[derive(NodeComponent)]
#[node_component(category = Physics)]
struct Invalid {
    value: f32,
}

fn main() {}
