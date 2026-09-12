#[path = "../src/volumetric/uniforms.rs"]
mod volumetric;

#[path = "uniform_encoding/layout.rs"]
mod layout;
#[path = "uniform_encoding/volumetric.rs"]
mod volumetric_tests;

#[path = "../src/uniforms.rs"]
mod uniforms;

#[cfg(feature = "post3d")]
#[path = "uniform_encoding/depth.rs"]
mod depth_tests;
#[path = "uniform_encoding/post.rs"]
mod post_tests;
