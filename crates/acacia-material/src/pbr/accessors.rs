use acacia_core::{AlphaMode, Color};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_render::material::TextureSampler;

use super::{Anisotropy, Clearcoat, Eye, Hair, PbrMaterial, ShadingModel, Sheen, Specular, Subsurface, Transmission};
use crate::material::PBR_TEXTURE_SLOT_COUNT;

impl PbrMaterial {
    /// The surface color, in sRGB.
    pub fn base_color(&self) -> Color {
        self.base_color
    }

    pub fn set_base_color(&mut self, base_color: Color) {
        self.base_color = base_color;
    }

    #[must_use]
    pub fn with_base_color(mut self, base_color: Color) -> Self {
        self.base_color = base_color;
        self
    }

    pub fn metallic(&self) -> f32 {
        self.metallic
    }

    pub fn set_metallic(&mut self, metallic: f32) {
        self.metallic = metallic;
    }

    #[must_use]
    pub fn with_metallic(mut self, metallic: f32) -> Self {
        self.metallic = metallic;
        self
    }

    pub fn roughness(&self) -> f32 {
        self.roughness
    }

    pub fn set_roughness(&mut self, roughness: f32) {
        self.roughness = roughness;
    }

    #[must_use]
    pub fn with_roughness(mut self, roughness: f32) -> Self {
        self.roughness = roughness;
        self
    }

    pub fn albedo_texture(&self) -> Option<&Handle<Texture>> {
        self.albedo_texture.as_ref()
    }

    pub fn set_albedo_texture(&mut self, albedo_texture: Option<Handle<Texture>>) {
        self.albedo_texture = albedo_texture;
    }

    #[must_use]
    pub fn with_albedo_texture(mut self, albedo_texture: Option<Handle<Texture>>) -> Self {
        self.albedo_texture = albedo_texture;
        self
    }

    pub fn normal_texture(&self) -> Option<&Handle<Texture>> {
        self.normal_texture.as_ref()
    }

    pub fn set_normal_texture(&mut self, normal_texture: Option<Handle<Texture>>) {
        self.normal_texture = normal_texture;
    }

    #[must_use]
    pub fn with_normal_texture(mut self, normal_texture: Option<Handle<Texture>>) -> Self {
        self.normal_texture = normal_texture;
        self
    }

    pub fn metallic_roughness_texture(&self) -> Option<&Handle<Texture>> {
        self.metallic_roughness_texture.as_ref()
    }

    pub fn set_metallic_roughness_texture(&mut self, metallic_roughness_texture: Option<Handle<Texture>>) {
        self.metallic_roughness_texture = metallic_roughness_texture;
    }

    #[must_use]
    pub fn with_metallic_roughness_texture(mut self, metallic_roughness_texture: Option<Handle<Texture>>) -> Self {
        self.metallic_roughness_texture = metallic_roughness_texture;
        self
    }

    /// The emitted light, linear RGB.
    pub fn emissive_color(&self) -> [f32; 3] {
        self.emissive_color
    }

    pub fn set_emissive_color(&mut self, emissive_color: [f32; 3]) {
        self.emissive_color = emissive_color;
    }

    #[must_use]
    pub fn with_emissive_color(mut self, emissive_color: [f32; 3]) -> Self {
        self.emissive_color = emissive_color;
        self
    }

    pub fn emissive_texture(&self) -> Option<&Handle<Texture>> {
        self.emissive_texture.as_ref()
    }

    pub fn set_emissive_texture(&mut self, emissive_texture: Option<Handle<Texture>>) {
        self.emissive_texture = emissive_texture;
    }

    #[must_use]
    pub fn with_emissive_texture(mut self, emissive_texture: Option<Handle<Texture>>) -> Self {
        self.emissive_texture = emissive_texture;
        self
    }

    pub fn normal_scale(&self) -> f32 {
        self.normal_scale
    }

    pub fn set_normal_scale(&mut self, normal_scale: f32) {
        self.normal_scale = normal_scale;
    }

    #[must_use]
    pub fn with_normal_scale(mut self, normal_scale: f32) -> Self {
        self.normal_scale = normal_scale;
        self
    }

    pub fn occlusion_strength(&self) -> f32 {
        self.occlusion_strength
    }

    pub fn set_occlusion_strength(&mut self, occlusion_strength: f32) {
        self.occlusion_strength = occlusion_strength;
    }

    #[must_use]
    pub fn with_occlusion_strength(mut self, occlusion_strength: f32) -> Self {
        self.occlusion_strength = occlusion_strength;
        self
    }

    pub fn emissive_strength(&self) -> f32 {
        self.emissive_strength
    }

    pub fn set_emissive_strength(&mut self, emissive_strength: f32) {
        self.emissive_strength = emissive_strength;
    }

    #[must_use]
    pub fn with_emissive_strength(mut self, emissive_strength: f32) -> Self {
        self.emissive_strength = emissive_strength;
        self
    }

    pub fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }

    pub fn set_alpha_mode(&mut self, alpha_mode: AlphaMode) {
        self.alpha_mode = alpha_mode;
    }

    #[must_use]
    pub fn with_alpha_mode(mut self, alpha_mode: AlphaMode) -> Self {
        self.alpha_mode = alpha_mode;
        self
    }

    pub fn tiling(&self) -> [f32; 2] {
        self.tiling
    }

    pub fn set_tiling(&mut self, tiling: [f32; 2]) {
        self.tiling = tiling;
    }

    #[must_use]
    pub fn with_tiling(mut self, tiling: [f32; 2]) -> Self {
        self.tiling = tiling;
        self
    }

    pub fn offset(&self) -> [f32; 2] {
        self.offset
    }

    pub fn set_offset(&mut self, offset: [f32; 2]) {
        self.offset = offset;
    }

    #[must_use]
    pub fn with_offset(mut self, offset: [f32; 2]) -> Self {
        self.offset = offset;
        self
    }

    pub fn uv_rotation(&self) -> f32 {
        self.uv_rotation
    }

    pub fn set_uv_rotation(&mut self, uv_rotation: f32) {
        self.uv_rotation = uv_rotation;
    }

    #[must_use]
    pub fn with_uv_rotation(mut self, uv_rotation: f32) -> Self {
        self.uv_rotation = uv_rotation;
        self
    }

    pub fn double_sided(&self) -> bool {
        self.double_sided
    }

    pub fn set_double_sided(&mut self, double_sided: bool) {
        self.double_sided = double_sided;
    }

    #[must_use]
    pub fn with_double_sided(mut self, double_sided: bool) -> Self {
        self.double_sided = double_sided;
        self
    }

    pub fn ior(&self) -> f32 {
        self.ior
    }

    pub fn set_ior(&mut self, ior: f32) {
        self.ior = ior;
    }

    #[must_use]
    pub fn with_ior(mut self, ior: f32) -> Self {
        self.ior = ior;
        self
    }

    pub fn shading_model(&self) -> ShadingModel {
        self.shading_model
    }

    pub fn set_shading_model(&mut self, shading_model: ShadingModel) {
        self.shading_model = shading_model;
    }

    #[must_use]
    pub fn with_shading_model(mut self, shading_model: ShadingModel) -> Self {
        self.shading_model = shading_model;
        self
    }

    pub fn lobe_flags(&self) -> u32 {
        self.lobe_flags
    }

    pub fn set_lobe_flags(&mut self, lobe_flags: u32) {
        self.lobe_flags = lobe_flags;
    }

    #[must_use]
    pub fn with_lobe_flags(mut self, lobe_flags: u32) -> Self {
        self.lobe_flags = lobe_flags;
        self
    }

    pub fn samplers(&self) -> &[TextureSampler; PBR_TEXTURE_SLOT_COUNT] {
        &self.samplers
    }

    pub fn set_samplers(&mut self, samplers: [TextureSampler; PBR_TEXTURE_SLOT_COUNT]) {
        self.samplers = samplers;
    }

    #[must_use]
    pub fn with_samplers(mut self, samplers: [TextureSampler; PBR_TEXTURE_SLOT_COUNT]) -> Self {
        self.samplers = samplers;
        self
    }

    #[must_use]
    pub fn with_clearcoat(mut self, clearcoat: Clearcoat) -> Self {
        self.set_clearcoat(clearcoat);
        self
    }

    #[must_use]
    pub fn with_sheen(mut self, sheen: Sheen) -> Self {
        self.set_sheen(sheen);
        self
    }

    #[must_use]
    pub fn with_specular(mut self, specular: Specular) -> Self {
        self.set_specular(specular);
        self
    }

    #[must_use]
    pub fn with_anisotropy(mut self, anisotropy: Anisotropy) -> Self {
        self.set_anisotropy(anisotropy);
        self
    }

    #[must_use]
    pub fn with_transmission(mut self, transmission: Transmission) -> Self {
        self.set_transmission(transmission);
        self
    }

    #[must_use]
    pub fn with_hair(mut self, hair: Hair) -> Self {
        self.set_hair(hair);
        self
    }

    #[must_use]
    pub fn with_eye(mut self, eye: Eye) -> Self {
        self.set_eye(eye);
        self
    }

    #[must_use]
    pub fn with_subsurface(mut self, subsurface: Subsurface) -> Self {
        self.set_subsurface(subsurface);
        self
    }
}
