using System.Numerics;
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
    public void AFailureThatRefusedNoValueIsAPlainInvalidOperation()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "2D light errors",
                "acacia_light2d_last_error",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component"
            )
        )
            return;
        Light2DException.ThrowIfFailed(StatusCode.Ok, "set");
        // Assert.Throws takes no derived type, so a Light2DException fails it.
        Assert.Throws<InvalidOperationException>(() =>
            Light2DException.ThrowIfFailed(StatusCode.ComponentNotFound, "set")
        );

        using var harness = new ScriptHarness();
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
}
