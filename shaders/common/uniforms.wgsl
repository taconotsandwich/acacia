// common/uniforms.wgsl - Per-frame camera uniform buffer
#import "../public/render/camera.wgsl"

@group(0) @binding(0)
var<uniform> camera: AcaciaCameraUniforms;
