using System.Reflection;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class PbrLobeApiTests
{
    [Theory]
    [InlineData("Clearcoat", "Factor", 0f)]
    [InlineData("Sheen", "Roughness", 0f)]
    [InlineData("Specular", "Factor", 1f)]
    [InlineData("Anisotropy", "Strength", 0f)]
    [InlineData("Transmission", "Factor", 0f)]
    [InlineData("Hair", "Specular", 0.5f)]
    [InlineData("Hair", "Shift", 0.035f)]
    [InlineData("Hair", "Scatter", 0f)]
    [InlineData("Eye", "CorneaIor", 1.376f)]
    [InlineData("Eye", "IrisDepth", 0f)]
    public void LobeParametersKeepTheirDefaultsAndRoundTrip(string lobe, string member, float expected)
    {
        PropertyInfo? property = typeof(PbrMaterial).GetProperty(lobe);
        Assert.NotNull(property);
        Assert.True(property.CanRead && property.CanWrite);
        object parameters = Activator.CreateInstance(property.PropertyType)!;
        PropertyInfo? parameter = property.PropertyType.GetProperty(member);
        Assert.NotNull(parameter);
        Assert.Equal(expected, parameter.GetValue(parameters));
        parameter.SetValue(parameters, 0.625f);
        Assert.Equal(0.625f, parameter.GetValue(parameters));
    }

    [Fact]
    public void ShadingPathReportsAnEnumWithoutASetter()
    {
        PropertyInfo? property = typeof(PbrMaterial).GetProperty("ShadingPath");
        Assert.NotNull(property);
        Assert.True(property.PropertyType.IsEnum);
        Assert.True(property.CanRead);
        Assert.False(property.CanWrite);
    }

    [Fact]
    public void ShadingModelIsAWritableEnumOfStandardHairAndEye()
    {
        PropertyInfo? property = typeof(PbrMaterial).GetProperty("ShadingModel");
        Assert.NotNull(property);
        Assert.Equal(typeof(ShadingModel), property.PropertyType);
        Assert.True(property.CanRead && property.CanWrite);
        Assert.Equal(0, (int)ShadingModel.Standard);
        Assert.Equal(1, (int)ShadingModel.Hair);
        Assert.Equal(2, (int)ShadingModel.Eye);
    }
}
