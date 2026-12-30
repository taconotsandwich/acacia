using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Editor.Testing;
using Acacia.Engine.Lighting2D;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

// The script harness runs with no other test beside it.
[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class Light2DExceptionTests
{
    [Fact]
    public unsafe void AFailureThatRefusedNoValueIsAPlainInvalidOperation()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "2D light errors",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component",
                "acacia_point_light2d_get",
                "acacia_point_light2d_set",
                "acacia_spot_light2d_get",
                "acacia_spot_light2d_set",
                "acacia_shadow_caster_get_shape",
                "acacia_shadow_caster_set_shape",
                "acacia_shadow_caster_clear",
                "acacia_light2d_last_error"
            )
        )
            return;
        using var harness = new ScriptHarness();
        Node lit = World.CreateNode(NodeDimension.D2);
        PointLight2D light = harness.AddComponent<PointLight2D>(lit);
        Assert.Throws<Light2DException>(() => light.Dither = -0.1f);

        Light2DException.ThrowIfFailed(StatusCode.Ok, "set");

        Node unlit = World.CreateNode(NodeDimension.D2);
        FfiPointLight2D valid = new()
        {
            ColorR = 1f,
            ColorG = 1f,
            ColorB = 1f,
            Intensity = 1f,
            Radius = 1f,
            Falloff = 1f,
            ShadowStrength = 1f,
            CastsShadows = 1,
        };
        StatusCode status = NativeMethods.acacia_point_light2d_set(unlit.Entity, (nint)(&valid));
        Assert.Equal(StatusCode.ComponentNotFound, status);
        // Assert.Throws takes no derived type, so a Light2DException fails it.
        Assert.Throws<InvalidOperationException>(() => Light2DException.ThrowIfFailed(status, "set"));

        FfiSpotLight2D validSpot = new()
        {
            ColorR = 1f,
            ColorG = 1f,
            ColorB = 1f,
            Intensity = 1f,
            Radius = 5f,
            Falloff = 1f,
            InnerAngle = 0.2f,
            OuterAngle = 0.5f,
            ShadowStrength = 1f,
            CastsShadows = 1,
        };
        StatusCode spotStatus = NativeMethods.acacia_spot_light2d_set(unlit.Entity, (nint)(&validSpot));
        Assert.Equal(StatusCode.ComponentNotFound, spotStatus);
        Assert.Throws<InvalidOperationException>(() => Light2DException.ThrowIfFailed(spotStatus, "set"));

        var caster = harness.AddComponent<ShadowCaster>(World.CreateNode(NodeDimension.D2));
        Assert.Throws<ArgumentNullException>(() => caster.Shape = null!);
        var shape = new[] { new Vector2(0, 0), new Vector2(1, 0), new Vector2(0.5f, 1) };
        caster.Shape = shape;
        var read = caster.Shape;
        Assert.Equal(shape, read);
        ((Vector2[])read)[0] = new Vector2(99, 99);
        Assert.Equal(shape, caster.Shape);
        var error = Assert.Throws<Light2DException>(() => caster.Shape = new[] { new Vector2(float.NaN, 0) });
        Assert.Equal(Light2DError.ShapeOutOfRange, error.Error);
        Assert.Equal(shape, caster.Shape);
        caster.Clear();
        Assert.Empty(caster.Shape);
    }

    [Fact]
    public void FfiPointLight2D_Layout_Matches_Rust()
    {
        Assert.Equal(44, Marshal.SizeOf<FfiPointLight2D>());
        Assert.Equal(24, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.Dither)).ToInt32());
        Assert.Equal(28, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.FalloffBands)).ToInt32());
        Assert.Equal(32, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.ShadowStrength)).ToInt32());
        Assert.Equal(36, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.ShadowSoftness)).ToInt32());
        Assert.Equal(40, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.CastsShadows)).ToInt32());
    }

    [Fact]
    public void FfiSpotLight2D_Layout_Matches_Rust()
    {
        Assert.Equal(52, Marshal.SizeOf<FfiSpotLight2D>());
        Assert.Equal(24, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.InnerAngle)).ToInt32());
        Assert.Equal(28, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.OuterAngle)).ToInt32());
        Assert.Equal(32, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.Dither)).ToInt32());
        Assert.Equal(36, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.FalloffBands)).ToInt32());
        Assert.Equal(40, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.ShadowStrength)).ToInt32());
        Assert.Equal(44, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.ShadowSoftness)).ToInt32());
        Assert.Equal(48, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.CastsShadows)).ToInt32());
    }

    [Fact]
    public unsafe void PointLight2D_FalloffBands_And_Dither_RoundTrip_And_Validate()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "PointLight2D",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component",
                "acacia_point_light2d_get",
                "acacia_point_light2d_set",
                "acacia_spot_light2d_get",
                "acacia_spot_light2d_set",
                "acacia_light2d_last_error"
            )
        )
            return;
        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D2);
        PointLight2D light = harness.AddComponent<PointLight2D>(node);

        Assert.Equal(0u, light.FalloffBands);
        Assert.Equal(0f, light.Dither);
        Assert.True(light.CastsShadows);
        Assert.Equal(1f, light.ShadowStrength);
        Assert.Equal(0f, light.ShadowSoftness);

        light.FalloffBands = 4u;
        light.Dither = 0.75f;
        light.CastsShadows = false;
        light.ShadowStrength = 0.4f;
        light.ShadowSoftness = 0.6f;
        Assert.Equal(4u, node.Require<PointLight2D>().FalloffBands);
        Assert.Equal(0.75f, node.Require<PointLight2D>().Dither);
        Assert.False(node.Require<PointLight2D>().CastsShadows);
        Assert.Equal(0.4f, node.Require<PointLight2D>().ShadowStrength);
        Assert.Equal(0.6f, node.Require<PointLight2D>().ShadowSoftness);

        foreach (float bad in new[] { -0.1f, 1.1f, float.NaN, float.PositiveInfinity })
        {
            Light2DException ditherEx = Assert.Throws<Light2DException>(() => light.Dither = bad);
            Assert.Equal(Light2DError.DitherOutOfRange, ditherEx.Error);
            Assert.Equal(0.75f, light.Dither);

            Light2DException strengthEx = Assert.Throws<Light2DException>(() => light.ShadowStrength = bad);
            Assert.Equal(Light2DError.ShadowStrengthOutOfRange, strengthEx.Error);
            Assert.Equal(0.4f, light.ShadowStrength);

            Light2DException softnessEx = Assert.Throws<Light2DException>(() => light.ShadowSoftness = bad);
            Assert.Equal(Light2DError.ShadowSoftnessOutOfRange, softnessEx.Error);
            Assert.Equal(0.6f, light.ShadowSoftness);
        }

        Node spotNode = World.CreateNode(NodeDimension.D2);
        SpotLight2D spot = harness.AddComponent<SpotLight2D>(spotNode);
        Assert.Equal(5f, spot.Radius);
        Assert.Equal(1f, spot.Falloff);
        Assert.Equal(0.3491f, spot.InnerAngle, 5);
        Assert.Equal(MathF.PI / 6f, spot.OuterAngle, 5);
        Assert.Equal(0u, spot.FalloffBands);
        Assert.Equal(0f, spot.Dither);
        Assert.True(spot.CastsShadows);
        Assert.Equal(1f, spot.ShadowStrength);
        Assert.Equal(0f, spot.ShadowSoftness);

        // Each C# property setter refuses InnerAngle > OuterAngle.
        Light2DException innerTooWide = Assert.Throws<Light2DException>(() => spot.InnerAngle = 1.0f);
        Assert.Equal(Light2DError.InnerAngleExceedsOuter, innerTooWide.Error);
        Light2DException outerTooNarrow = Assert.Throws<Light2DException>(() => spot.OuterAngle = 0.1f);
        Assert.Equal(Light2DError.InnerAngleExceedsOuter, outerTooNarrow.Error);

        foreach (float badAngle in new[] { -0.1f, MathF.PI + 0.1f, float.NaN, float.PositiveInfinity })
        {
            Light2DException innerRange = Assert.Throws<Light2DException>(() => spot.InnerAngle = badAngle);
            Assert.Equal(Light2DError.SpotAngleOutOfRange, innerRange.Error);
            Light2DException outerRange = Assert.Throws<Light2DException>(() => spot.OuterAngle = badAngle);
            Assert.Equal(Light2DError.SpotAngleOutOfRange, outerRange.Error);
        }

        // A single C ABI set that widens or narrows both angles at once is accepted.
        FfiSpotLight2D widened = new()
        {
            ColorR = 1f,
            ColorG = 0.5f,
            ColorB = 0.25f,
            Intensity = 2f,
            Radius = 9f,
            Falloff = 1.5f,
            InnerAngle = 0.9f,
            OuterAngle = 1.4f,
            Dither = 0.5f,
            FalloffBands = 3u,
            ShadowStrength = 0.7f,
            ShadowSoftness = 0.3f,
            CastsShadows = 1,
        };
        Assert.Equal(StatusCode.Ok, NativeMethods.acacia_spot_light2d_set(spotNode.Entity, (nint)(&widened)));
        Assert.Equal(0.9f, spot.InnerAngle);
        Assert.Equal(1.4f, spot.OuterAngle);

        FfiSpotLight2D narrowed = widened;
        narrowed.InnerAngle = 0.1f;
        narrowed.OuterAngle = 0.2f;
        Assert.Equal(StatusCode.Ok, NativeMethods.acacia_spot_light2d_set(spotNode.Entity, (nint)(&narrowed)));
        Assert.Equal(0.1f, spot.InnerAngle);
        Assert.Equal(0.2f, spot.OuterAngle);
        Assert.Equal(3u, spot.FalloffBands);
        Assert.Equal(0.5f, spot.Dither);
        Assert.True(spot.CastsShadows);
        Assert.Equal(0.7f, spot.ShadowStrength);
        Assert.Equal(0.3f, spot.ShadowSoftness);
    }
}
