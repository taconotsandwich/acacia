struct PbrSurface {
    base_color: vec4<f32>,
    normal:     vec3<f32>,
    metallic:   f32,
    roughness:  f32,
    occlusion:  f32,
    emissive:   vec3<f32>,
    // Clearcoat lobe. `clearcoat` is the coat strength (0 = no coat, so the
    // deferred path leaves these at rest). `clearcoat_normal` defaults to the
    // geometric normal and is only perturbed by an authored coat normal map.
    clearcoat:           f32,
    clearcoat_roughness: f32,
    clearcoat_normal:    vec3<f32>,
    // Sheen lobe. `sheen_color` is the sheen tint (black = no sheen, so the
    // deferred path leaves these at rest). `sheen_roughness` controls the
    // Charlie lobe width.
    sheen_color:         vec3<f32>,
    sheen_roughness:     f32,
    // Specular lobe (KHR_materials_specular + KHR_materials_ior).
    // `specular_f0` is the final dielectric normal-incidence reflectance
    // (ior-derived F0 * specular color * strength) and `specular_f90` the
    // grazing reflectance (the specular strength). They rest at the classic
    // 0.04 / 1.0, so `pbr_light` produces identical results for materials
    // without the lobe.
    specular_f0:         vec3<f32>,
    specular_f90:        f32,
    // Transmission + volume (KHR_materials_transmission / _volume).
    // `transmission` is the transmitted fraction of the dielectric diffuse
    // component; `thickness` the volume depth in world units under the
    // fragment. Both rest at 0.0 (opaque, thin-walled).
    transmission:        f32,
    thickness:           f32,
    // Anisotropy (KHR_materials_anisotropy). `anisotropy` is the signed
    // strength in [-1, 1] (0 = isotropic, so the deferred/standard path is
    // unchanged). `aniso_t` is the world-space anisotropy tangent direction,
    // already rotated and Gram-Schmidt orthogonalized against the shading
    // normal; it rests at (0,0,0) when the frame is isotropic or degenerate.
    anisotropy:          f32,
    aniso_t:             vec3<f32>,
};
