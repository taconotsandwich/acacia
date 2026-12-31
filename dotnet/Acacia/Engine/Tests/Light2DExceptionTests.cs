using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Editor.Testing;
using Acacia.Engine.Lighting2D;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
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
    public unsafe void LightsRefuseAColorAndADirectionWithTheirErrorsAndKeepTheirOwn()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "2D light refused values",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component",
                "acacia_point_light2d_get",
                "acacia_point_light2d_set",
                "acacia_directional_light2d_get",
                "acacia_directional_light2d_set",
                "acacia_light2d_last_error"
            )
        )
            return;
        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D2);
        PointLight2D point = harness.AddComponent<PointLight2D>(node);
        DirectionalLight2D directional = harness.AddComponent<DirectionalLight2D>(node);

        var color = new Color(0.25f, 0.5f, 0.75f);
        point.Color = color;
        point.Intensity = 2f;
        point.Radius = 3f;
        point.Falloff = 1.5f;

        // A Color holds no channel outside 0..=1, so only a record of the C ABI can carry one.
        FfiPointLight2D record;
        Assert.Equal(StatusCode.Ok, NativeMethods.acacia_point_light2d_get(node.Entity, (nint)(&record)));
        foreach (float bad in new[] { -0.1f, 1.1f, float.NaN, float.PositiveInfinity })
        {
            FfiPointLight2D refused = record;
            refused.ColorG = bad;
            StatusCode status = NativeMethods.acacia_point_light2d_set(node.Entity, (nint)(&refused));
            Assert.Equal(StatusCode.InvalidArgument, status);
            Light2DException colorEx = Assert.Throws<Light2DException>(() =>
                Light2DException.ThrowIfFailed(status, "set")
            );
            Assert.Equal(Light2DError.ColorOutOfRange, colorEx.Error);
            Assert.Contains(
                "2D light color channels must be finite and in 0..=1",
                colorEx.Message,
                StringComparison.Ordinal
            );
            Assert.Equal(color, point.Color);
        }

        Refuses(Light2DError.IntensityOutOfRange, "2D light intensity must be finite and non-negative", () =>
            point.Intensity = -1f
        );
        Refuses(Light2DError.RadiusOutOfRange, "2D point light radius must be finite and positive", () =>
            point.Radius = 0f
        );
        Refuses(Light2DError.FalloffOutOfRange, "2D point light falloff must be finite and positive", () =>
            point.Falloff = float.NaN
        );
        Assert.Equal((2f, 3f, 1.5f), (point.Intensity, point.Radius, point.Falloff));

        var direction = new Vector2(3f, -4f);
        directional.Direction = direction;
        foreach (
            Vector2 bad in new[] { Vector2.Zero, new Vector2(float.NaN, 1f), new Vector2(1f, float.NegativeInfinity) }
        )
        {
            Refuses(
                Light2DError.DirectionOutOfRange,
                "2D directional light direction must be finite and not zero",
                () => directional.Direction = bad
            );
            Assert.Equal(direction, directional.Direction);
        }
        Refuses(Light2DError.IntensityOutOfRange, "2D light intensity must be finite and non-negative", () =>
            directional.Intensity = float.PositiveInfinity
        );
    }

    private static void Refuses(Light2DError error, string rule, Action write)
    {
        Light2DException refused = Assert.Throws<Light2DException>(write);
        Assert.Equal(error, refused.Error);
        Assert.Contains(rule, refused.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void FfiPointLight2D_Layout_Matches_Rust()
    {
        Assert.Equal(112, Marshal.SizeOf<FfiPointLight2D>());
        Assert.Equal(24, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.Dither)).ToInt32());
        Assert.Equal(28, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.FalloffBands)).ToInt32());
        Assert.Equal(32, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.ShadowStrength)).ToInt32());
        Assert.Equal(36, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.ShadowSoftness)).ToInt32());
        Assert.Equal(40, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.TargetSortLayers)).ToInt32());
        Assert.Equal(72, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.CastsShadows)).ToInt32());
        Assert.Equal(80, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.Cookie)).ToInt32());
    }

    [Fact]
    public void FfiSpotLight2D_Layout_Matches_Rust()
    {
        Assert.Equal(120, Marshal.SizeOf<FfiSpotLight2D>());
        Assert.Equal(24, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.InnerAngle)).ToInt32());
        Assert.Equal(28, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.OuterAngle)).ToInt32());
        Assert.Equal(32, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.Dither)).ToInt32());
        Assert.Equal(36, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.FalloffBands)).ToInt32());
        Assert.Equal(40, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.ShadowStrength)).ToInt32());
        Assert.Equal(44, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.ShadowSoftness)).ToInt32());
        Assert.Equal(48, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.TargetSortLayers)).ToInt32());
        Assert.Equal(80, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.CastsShadows)).ToInt32());
        Assert.Equal(88, Marshal.OffsetOf<FfiSpotLight2D>(nameof(FfiSpotLight2D.Cookie)).ToInt32());
    }

    [Fact]
    public void FfiDirectionalAndAmbientLight_Layouts_Match_Rust()
    {
        Assert.Equal(56, Marshal.SizeOf<FfiDirectionalLight2D>());
        Assert.Equal(
            24,
            Marshal.OffsetOf<FfiDirectionalLight2D>(nameof(FfiDirectionalLight2D.TargetSortLayers)).ToInt32()
        );
        Assert.Equal(48, Marshal.SizeOf<FfiAmbientLight>());
        Assert.Equal(16, Marshal.OffsetOf<FfiAmbientLight>(nameof(FfiAmbientLight.TargetSortLayers)).ToInt32());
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
                "acacia_directional_light2d_get",
                "acacia_directional_light2d_set",
                "acacia_ambient_light_get",
                "acacia_ambient_light_set",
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

        AssertTargetSortLayersRoundTrip(harness);
    }

    private static void AssertTargetSortLayersRoundTrip(ScriptHarness harness)
    {
        Node node = World.CreateNode(NodeDimension.D2);
        PointLight2D point = harness.AddComponent<PointLight2D>(node);
        SpotLight2D spot = harness.AddComponent<SpotLight2D>(node);
        DirectionalLight2D dir = harness.AddComponent<DirectionalLight2D>(node);
        AmbientLight amb = harness.AddComponent<AmbientLight>(node);

        SortLayer[] unsorted = [new(255), new(3), new(0), new(3), new(128), new(127), new(31), new(32), new(0)];
        SortLayer[] expected = [new(0), new(3), new(31), new(32), new(127), new(128), new(255)];

        Assert.Empty(point.TargetSortLayers);
        Assert.Empty(spot.TargetSortLayers);
        Assert.Empty(dir.TargetSortLayers);
        Assert.Empty(amb.TargetSortLayers);

        Assert.Throws<ArgumentNullException>(() => point.TargetSortLayers = null!);
        Assert.Throws<ArgumentNullException>(() => spot.TargetSortLayers = null!);
        Assert.Throws<ArgumentNullException>(() => dir.TargetSortLayers = null!);
        Assert.Throws<ArgumentNullException>(() => amb.TargetSortLayers = null!);

        point.TargetSortLayers = unsorted;
        spot.TargetSortLayers = unsorted;
        dir.TargetSortLayers = unsorted;
        amb.TargetSortLayers = unsorted;

        Assert.Equal(expected, point.TargetSortLayers);
        Assert.Equal(expected, spot.TargetSortLayers);
        Assert.Equal(expected, dir.TargetSortLayers);
        Assert.Equal(expected, amb.TargetSortLayers);

        point.TargetSortLayers = Array.Empty<SortLayer>();
        Assert.Empty(point.TargetSortLayers);
    }

    [Fact]
    public void A_Point_And_A_Spot_Light_Take_Any_Texture_As_Their_Cookie()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "2D light cookies",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component",
                "acacia_point_light2d_get",
                "acacia_point_light2d_set",
                "acacia_spot_light2d_get",
                "acacia_spot_light2d_set"
            )
        )
            return;
        using var harness = new ScriptHarness();
        PointLight2D point = harness.AddComponent<PointLight2D>(World.CreateNode(NodeDimension.D2));
        SpotLight2D spot = harness.AddComponent<SpotLight2D>(World.CreateNode(NodeDimension.D2));
        Assert.Equal(TextureRef.Empty, point.Cookie);
        Assert.Equal(TextureRef.Empty, spot.Cookie);

        AssetId id = AssetId.FromUuid(new Guid("0b6f1a52-3c1d-4f7e-9a40-6d2e8c5b7a11"));
        TextureRef[] cookies =
        [
            AssetRef<TextureAsset>.From(id),
            AssetRef<RenderTextureAsset>.From(id),
            TextureRef.From(RuntimeTexture.WrapBorrowed(0x0000_0003_0000_0001)),
            TextureRef.From(RuntimeRenderTexture.WrapBorrowed(0x0000_0004_0000_0002)),
        ];
        foreach (TextureRef cookie in cookies)
        {
            point.Cookie = cookie;
            spot.Cookie = cookie;
            Assert.Equal(cookie, point.Cookie);
            Assert.Equal(cookie, spot.Cookie);
        }

        point.Radius = 3f;
        spot.OuterAngle = 1f;
        Assert.Equal(cookies[^1], point.Cookie);
        Assert.Equal(cookies[^1], spot.Cookie);

        point.Cookie = TextureRef.Empty;
        spot.Cookie = TextureRef.Empty;
        Assert.Equal(TextureRef.Empty, point.Cookie);
        Assert.Equal(TextureRef.Empty, spot.Cookie);
        Assert.Equal(3f, point.Radius);
        Assert.Equal(1f, spot.OuterAngle);
    }
}
