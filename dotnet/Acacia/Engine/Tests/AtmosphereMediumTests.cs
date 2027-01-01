using System.Numerics;
using Acacia.Engine.Environments;
using Xunit;

namespace Acacia.Engine.Tests;

public class AtmosphereMediumTests
{
    private static bool Available() =>
        NativeFfiFixture.IsAvailable(
            "environment.medium",
            new[]
            {
                "acacia_environment_medium_earth",
                "acacia_environment_medium_transmittance_to_top",
                "acacia_environment_mie_phase",
            }
        );

    [Fact]
    public void NativeMediumQueriesEvaluateEarthWithoutAnEntity()
    {
        if (!Available())
            return;
        var medium = AtmosphereMedium.Earth;
        Assert.Equal(100f, medium.Thickness());
        Assert.Equal(1f, medium.RayleighDensity(0f));
        Assert.Equal(1f, medium.MieDensity(0f));
        Assert.Equal(1f, medium.OzoneDensity(25f));
        var sample = medium.Sample(0f);
        Assert.Equal(medium.RayleighScattering, sample.RayleighScattering);
        Assert.Equal(medium.MieScattering, sample.MieScattering);
        Assert.True(sample.Extinction.X > sample.RayleighScattering.X);
        Assert.True(medium.RayHitsGround(medium.BottomRadius + 1f, -1f));
        Assert.Equal(1f, medium.DistanceToGround(medium.BottomRadius + 1f, -1f), 3);
        Assert.Equal(100f, medium.DistanceToTop(medium.BottomRadius, 1f), 3);
        var zenith = medium.TransmittanceToTop(medium.BottomRadius, 1f);
        var horizon = medium.TransmittanceToTop(medium.BottomRadius, 0f);
        Assert.True(horizon.X < zenith.X && horizon.Y < zenith.Y && horizon.Z < zenith.Z);
        var depth = medium.OpticalDepth(medium.BottomRadius, 1f, 10f);
        var transmission = medium.Transmittance(medium.BottomRadius, 1f, 10f);
        Assert.Equal(MathF.Exp(-depth.X), transmission.X, 6);
    }

    [Fact]
    public void ManagedMediumFieldsReachNativeQueries()
    {
        if (!Available())
            return;
        var medium = AtmosphereMedium.Earth;
        medium.RayleighScattering = Vector3.Zero;
        medium.MieScattering = Vector3.Zero;
        medium.MieAbsorption = Vector3.Zero;
        medium.OzoneAbsorption = Vector3.Zero;
        Assert.Equal(Vector3.Zero, medium.Sample(0f).Extinction);
        Assert.Equal(Vector3.One, medium.TransmittanceToTop(medium.BottomRadius, 1f));
    }

    [Fact]
    public void ManagedPhaseQueriesKeepTheNearForwardPeak()
    {
        if (!Available())
            return;
        Assert.True(AtmosphereMedium.MiePhase(1f, 0.9999f) > 1_000_000f);
        Assert.Equal(AtmosphereMedium.RayleighPhase(0.3f), AtmosphereMedium.MiePhase(0.3f, 0f), 6);
    }

    [Fact]
    public void AnUnsetMediumIsTheEarthAndACopyKeepsItsOwnValues()
    {
        if (!Available())
            return;
        AtmosphereMedium unset = default;
        Assert.Equal(AtmosphereMedium.Earth, unset);
        Assert.Equal(1f, unset.RayleighDensity(0f));
        AtmosphereMedium copy = unset;
        copy.BottomRadius = unset.BottomRadius + 1f;
        Assert.True(copy != unset);
        Assert.Equal(AtmosphereMedium.Earth, unset);
    }
}
