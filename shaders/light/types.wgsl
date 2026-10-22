#import "data.wgsl"

@group(1) @binding(0)
var<storage, read> light_buffer: LightBuffer3D;
