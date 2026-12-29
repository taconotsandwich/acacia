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
        };
        StatusCode status = NativeMethods.acacia_point_light2d_set(unlit.Entity, (nint)(&valid));
        Assert.Equal(StatusCode.ComponentNotFound, status);
        // Assert.Throws takes no derived type, so a Light2DException fails it.
        Assert.Throws<InvalidOperationException>(() => Light2DException.ThrowIfFailed(status, "set"));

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
        Assert.Equal(32, Marshal.SizeOf<FfiPointLight2D>());
        Assert.Equal(24, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.Dither)).ToInt32());
        Assert.Equal(28, Marshal.OffsetOf<FfiPointLight2D>(nameof(FfiPointLight2D.FalloffBands)).ToInt32());
    }

    [Fact]
    public void PointLight2D_FalloffBands_And_Dither_RoundTrip_And_Validate()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "PointLight2D",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component",
                "acacia_point_light2d_get",
                "acacia_point_light2d_set",
                "acacia_light2d_last_error"
            )
        )
            return;
        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D2);
        PointLight2D light = harness.AddComponent<PointLight2D>(node);

        Assert.Equal(0u, light.FalloffBands);
        Assert.Equal(0f, light.Dither);

        light.FalloffBands = 4u;
        light.Dither = 0.75f;
        Assert.Equal(4u, node.Require<PointLight2D>().FalloffBands);
        Assert.Equal(0.75f, node.Require<PointLight2D>().Dither);

        foreach (float bad in new[] { -0.1f, 1.1f, float.NaN, float.PositiveInfinity })
        {
            Light2DException ex = Assert.Throws<Light2DException>(() => light.Dither = bad);
            Assert.Equal(Light2DError.DitherOutOfRange, ex.Error);
            Assert.Equal(0.75f, light.Dither);
        }
    }
}
