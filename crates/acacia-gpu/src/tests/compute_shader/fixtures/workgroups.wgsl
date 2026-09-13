@compute @workgroup_size(64, 1, 1)
fn scale() {}
@compute @workgroup_size(32, 2, 1)
fn offset() {}
