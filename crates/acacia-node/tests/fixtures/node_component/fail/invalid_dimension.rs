use acacia_node::NodeComponent;

#[derive(NodeComponent)]
#[node_component(key = "diagnostics.dimension", category = Physics, dimension = Requires4D)]
struct Invalid {
    value: f32,
}

fn main() {}
