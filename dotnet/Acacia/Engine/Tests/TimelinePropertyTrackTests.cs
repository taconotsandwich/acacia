using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Property tracks generated from <see cref="AnimationPropertyAttribute"/> work like built-in
/// tracks: an authored timeline names each one by its class's full type name, the baked document
/// loads through the asset system, and the player writes the component members. No test here
/// registers a track; the generated module initializers did when this assembly loaded.
/// </summary>
public sealed class TimelinePropertyTrackTests : IDisposable
{
    private const float Tolerance = 1e-5f;
    private readonly Entity _lampEntity = new Entity(0x0000_0001_0000_0301);

    public TimelinePropertyTrackTests()
    {
        // Other tests clear the registry; leaving play mode restores the generated tracks.
        TimelineRegistry.ResetForPlayExit();
        TimelineBlendCoordinator.ResetForTests();
        DataBridge.ClearCache();
    }

    public void Dispose()
    {
        PropertyTrackLamps.Placed.Remove(_lampEntity);
        DataBridge.ClearCache();
    }

    [Fact]
    public void AuthoredTimeline_NamesEachGeneratedTrackByItsFullTypeName()
    {
        Assert.Equal(LampIntensityTrack.AcaciaTrackTypeName, typeof(LampIntensityTrack).FullName);
        Assert.Equal(LampOffsetTrack.AcaciaTrackTypeName, typeof(LampOffsetTrack).FullName);
        Assert.Equal(LampDriftTrack.AcaciaTrackTypeName, typeof(LampDriftTrack).FullName);
        Assert.Equal(LampChannelsTrack.AcaciaTrackTypeName, typeof(LampChannelsTrack).FullName);
        Assert.Equal(LampSpinTrack.AcaciaTrackTypeName, typeof(LampSpinTrack).FullName);
        Assert.Equal(LampTintTrack.AcaciaTrackTypeName, typeof(LampTintTrack).FullName);

        Assert.Equal(
            new[]
            {
                LampIntensityTrack.AcaciaTrackTypeId,
                LampOffsetTrack.AcaciaTrackTypeId,
                LampDriftTrack.AcaciaTrackTypeId,
                LampChannelsTrack.AcaciaTrackTypeId,
                LampSpinTrack.AcaciaTrackTypeId,
                LampTintTrack.AcaciaTrackTypeId,
            },
            LoadPropertyTracks().Tracks.Select(track => track.TypeId)
        );
    }

    [Fact]
    public void GeneratedTracks_WriteTheComponentMembersAtSampledTimes()
    {
        PropertyTrackLamp lamp = PlaceLamp();
        TimelinePlayer player = Play(LoadPropertyTracks());

        foreach (float time in new[] { 0.5f, 1f, 1.5f })
        {
            player.Tick(0.5f);
            ((ILateUpdate)player).LateUpdate();
            AssertLampAt(time, lamp);
        }
    }

    [Fact]
    public void GeneratedTracks_PlayAgainAfterLeavingPlayMode()
    {
        PropertyTrackLamp first = PlaceLamp();
        TimelinePlayer player = Play(LoadPropertyTracks());
        player.Tick(0.5f);
        ((ILateUpdate)player).LateUpdate();
        AssertLampAt(0.5f, first);

        TimelineBlendCoordinator.ResetForPlayExit();
        TimelineRegistry.ResetForPlayExit();
        DataBridge.ClearCache();

        PropertyTrackLamp second = PlaceLamp();
        player = Play(LoadPropertyTracks());
        player.Tick(1f);
        ((ILateUpdate)player).LateUpdate();
        AssertLampAt(1f, second);
    }

    private PropertyTrackLamp PlaceLamp()
    {
        var lamp = new PropertyTrackLamp();
        PropertyTrackLamps.Placed[_lampEntity] = lamp;
        return lamp;
    }

    private TimelinePlayer Play(TimelineDefinition timeline)
    {
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(timeline, new TimelineBindingSet().BindEntity(new TimelineBindingId("Lamp"), _lampEntity));
        player.Play();
        return player;
    }

    private static TimelineDefinition LoadPropertyTracks()
    {
        AssetId id = TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.PropertyTracks);
        using var handle = Assets.Load(AssetRef<TimelineAsset>.From(id));
        Assert.True(handle.IsLoaded, handle.Error);
        return Assert.IsType<TimelineDefinition>(handle.Asset.Timeline);
    }

    // Every clip of the document runs linearly from time 0 to 2.
    private static void AssertLampAt(float t, PropertyTrackLamp lamp)
    {
        Quaternion spin = Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI * t / 2f);
        AssertNear("Intensity", new(2f * t, 0f, 0f, 0f), new(lamp.Intensity, 0f, 0f, 0f));
        AssertNear("Offset", new(t, -2f * t, 0f, 0f), new(lamp.Offset, 0f, 0f));
        AssertNear("Drift", new(t, 2f * t, 3f * t, 0f), new(lamp.Drift, 0f));
        AssertNear("Channels", new(t, 2f * t, 3f * t, 4f * t), lamp.Channels);
        AssertNear(
            "Spin",
            new(spin.X, spin.Y, spin.Z, spin.W),
            new(lamp.Spin.X, lamp.Spin.Y, lamp.Spin.Z, lamp.Spin.W)
        );
        AssertNear("Tint", new(1f, 0.5f, 0.25f, t / 2f), new(lamp.Tint.R, lamp.Tint.G, lamp.Tint.B, lamp.Tint.A));
    }

    private static void AssertNear(string member, Vector4 expected, Vector4 actual) =>
        Assert.True(Vector4.Distance(expected, actual) <= Tolerance, $"{member}: expected {expected}, got {actual}");
}
