using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class MaterialOverridesTests
{
    [Fact]
    public void MaterialPropertyKey_HashesTheUtf8NameAsTheEngineDoes()
    {
        // The values of pbr_material_keys::BASE_COLOR and ::METALLIC in acacia-render3d.
        Assert.Equal(0x6303c5bde12805cbUL, new MaterialPropertyKey("base_color").Bits);
        Assert.Equal(0x8d2a117086cc4292UL, new MaterialPropertyKey("metallic").Bits);
    }

    [Fact]
    public void MaterialPropertyKey_ComparesByHash()
    {
        var tint = new MaterialPropertyKey("tint");

        Assert.Equal(tint, new MaterialPropertyKey("tint"));
        Assert.True(tint == new MaterialPropertyKey("tint"));
        Assert.True(tint != new MaterialPropertyKey("glow"));
        Assert.False(tint.Equals((object)new MaterialPropertyKey("glow")));
        Assert.Equal(tint.GetHashCode(), new MaterialPropertyKey("tint").GetHashCode());
        Assert.Equal("MaterialPropertyKey(0x6303c5bde12805cb)", new MaterialPropertyKey("base_color").ToString());
    }

    [Fact]
    public void MaterialPropertyKey_RejectsANullName()
    {
        Assert.Throws<ArgumentNullException>(() => new MaterialPropertyKey(null!));
    }

    [Fact]
    public void BuiltinMaterialKeys_NameTheirPropertiesBySnakeCaseName()
    {
        Assert.Equal(new MaterialPropertyKey("base_color"), UnlitMaterialKeys.BaseColor);
        Assert.Equal(new MaterialPropertyKey("albedo_texture"), UnlitMaterialKeys.AlbedoTexture);
        Assert.Equal(new MaterialPropertyKey("shininess"), LitMaterialKeys.Shininess);
        Assert.Equal(new MaterialPropertyKey("metallic"), PbrMaterialKeys.Metallic);
        Assert.Equal(new MaterialPropertyKey("uv_rotation"), PbrMaterialKeys.UVRotation);
        Assert.Equal(new MaterialPropertyKey("metallic_roughness_texture"), PbrMaterialKeys.MetallicRoughnessTexture);
        Assert.Equal(new MaterialPropertyKey("outline_width"), StylizedMaterialKeys.OutlineWidth);
    }

    [Fact]
    public void ProjectMaterial_WritesTheOverridesItWasMadeOver()
    {
        var renderer = new MeshRenderer(new Entity(97));
        var surface = new Surface(renderer.MaterialOverrides);

        Assert.Same(renderer.MaterialOverrides, surface.Overrides);
        Assert.Throws<ArgumentNullException>(() => new Surface(null!));
    }

    private sealed class Surface : ProjectMaterial
    {
        public Surface(MaterialOverrides overrides)
            : base(overrides) { }
    }
}
