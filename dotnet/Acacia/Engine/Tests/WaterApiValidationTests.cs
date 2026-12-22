using System.Numerics;
using Acacia.Engine.Water;
using Xunit;

namespace Acacia.Engine.Tests;

public class WaterApiValidationTests
{
    [Fact]
    public void WaterSurface_RejectsInvalidValuesBeforeNativeCall()
    {
        var surface = new WaterSurface(TestEntity(1));

        Assert.Throws<ArgumentOutOfRangeException>(() => surface.Kind = (WaterKind)2);
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.WindSpeed = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.WindDirection = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.Fetch = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.Choppiness = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.Absorption = new Vector3(0.3f, -0.1f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.Scattering = new Vector3(float.NaN, 0f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.Footprint = new Vector2(10f, 0f));
    }

    [Fact]
    public void WaterSurface_IsAnEnableableComponent()
    {
        Assert.True(typeof(IEnableableComponent).IsAssignableFrom(typeof(WaterSurface)));
        Assert.True(typeof(Component3D).IsAssignableFrom(typeof(WaterSurface)));
    }

    [Fact]
    public void Buoyancy_RejectsInvalidValuesBeforeNativeCall()
    {
        var buoyancy = new Buoyancy(TestEntity(1));

        Assert.Throws<ArgumentOutOfRangeException>(() => buoyancy.Center = new Vector3(0f, float.NaN, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => buoyancy.Size = new Vector3(1f, 0f, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => buoyancy.Size = new Vector3(float.PositiveInfinity, 1f, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => buoyancy.Resolution = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => buoyancy.Resolution = Buoyancy.MaxResolution + 1);
        Assert.Throws<ArgumentOutOfRangeException>(() => buoyancy.WaterDensity = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => buoyancy.Drag = float.NaN);
    }

    [Fact]
    public void Buoyancy_IsAnEnableableComponent()
    {
        Assert.True(typeof(IEnableableComponent).IsAssignableFrom(typeof(Buoyancy)));
        Assert.True(typeof(Component3D).IsAssignableFrom(typeof(Buoyancy)));
    }

    [Fact]
    public void Water_SampleMany_RejectsShortDestinationsAndNonFinitePositionsBeforeNativeCall()
    {
        var positions = new[] { Vector3.Zero, Vector3.One };

        Assert.Throws<ArgumentException>(() => Water.Water.SampleMany(positions, new WaterSample[1], new bool[2]));
        Assert.Throws<ArgumentException>(() => Water.Water.SampleMany(positions, new WaterSample[2], new bool[1]));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Water.Water.SampleMany(new[] { new Vector3(0f, float.NaN, 0f) }, new WaterSample[1], new bool[1])
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Water.Water.TrySample(new Vector3(float.PositiveInfinity, 0f, 0f), out _)
        );
    }

    [Fact]
    public void Water_SampleMany_OfNoPositionsFindsNoWater()
    {
        Assert.Equal(0, Water.Water.SampleMany(ReadOnlySpan<Vector3>.Empty, Span<WaterSample>.Empty, Span<bool>.Empty));
    }

    [Fact]
    public void Water_SampleMany_IntoAList_ClearsItOnlyOnceThePositionsAreAccepted()
    {
        var samples = new List<WaterSample?> { new WaterSample(1f, Vector3.UnitY, 0f), null };

        Assert.Throws<ArgumentNullException>(() => Water.Water.SampleMany(ReadOnlySpan<Vector3>.Empty, null!));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Water.Water.SampleMany(new[] { new Vector3(float.NaN, 0f, 0f) }, samples)
        );
        Assert.Equal(2, samples.Count);
        Assert.Equal(0, Water.Water.SampleMany(ReadOnlySpan<Vector3>.Empty, samples));
        Assert.Empty(samples);
    }

    private static Entity TestEntity(ulong bits) => new Entity(bits);
}
