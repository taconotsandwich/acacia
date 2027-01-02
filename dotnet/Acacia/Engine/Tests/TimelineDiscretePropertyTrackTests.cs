using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Generated discrete property tracks (the bool, int, enum and asset reference members of
/// <see cref="PropertyTrackLamp"/>) play like the continuous ones: the authored document bakes
/// and loads through the asset system, and the player writes each key's value from exactly its
/// time and holds the last key after it.
/// </summary>
public sealed class TimelineDiscretePropertyTrackTests : IDisposable
{
    private static readonly AssetRef<PropertyTrackGlow> Bright = AssetRef<PropertyTrackGlow>.Parse(
        "5f0c6a52-3d1e-4b8a-9c47-2e61d0f3a9b1"
    );
    private static readonly AssetRef<PropertyTrackGlow> Dim = AssetRef<PropertyTrackGlow>.Parse(
        "0b7e9d24-6a13-4c5f-8e21-9d3a4b5c6d7e"
    );
    private readonly Entity _lampEntity = new Entity(0x0000_0001_0000_0302);

    public TimelineDiscretePropertyTrackTests()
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
    public void AuthoredTimeline_NamesEachDiscreteTrackByItsFullTypeName()
    {
        Assert.Equal(
            new[]
            {
                LampLitTrack.AcaciaTrackTypeId,
                LampLevelTrack.AcaciaTrackTypeId,
                LampModeTrack.AcaciaTrackTypeId,
                LampGlowTrack.AcaciaTrackTypeId,
            },
            LoadDiscreteTracks().Tracks.Select(track => track.TypeId)
        );
    }

    [Fact]
    public void GeneratedTracks_WriteEachKeyFromExactlyItsTimeAndHoldTheLast()
    {
        PropertyTrackLamp lamp = PlaceLamp();
        TimelinePlayer player = Play(LoadDiscreteTracks());

        // Times 0.5, 1.0 (the second key), 1.25, 1.5 (the last key) and 1.75.
        foreach (var (delta, time) in new[] { (0.5f, 0.5f), (0.5f, 1f), (0.25f, 1.25f), (0.25f, 1.5f), (0.25f, 1.75f) })
        {
            player.Tick(delta);
            ((ILateUpdate)player).LateUpdate();
            AssertLampAt(time, lamp);
        }
    }

    [Fact]
    public void GeneratedTracks_PlayAgainAfterLeavingPlayMode()
    {
        PropertyTrackLamp first = PlaceLamp();
        TimelinePlayer player = Play(LoadDiscreteTracks());
        player.Tick(0.5f);
        ((ILateUpdate)player).LateUpdate();
        AssertLampAt(0.5f, first);

        TimelineBlendCoordinator.ResetForPlayExit();
        TimelineRegistry.ResetForPlayExit();
        DataBridge.ClearCache();

        PropertyTrackLamp second = PlaceLamp();
        player = Play(LoadDiscreteTracks());
        player.Tick(1.5f);
        ((ILateUpdate)player).LateUpdate();
        AssertLampAt(1.5f, second);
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

    private static TimelineDefinition LoadDiscreteTracks()
    {
        AssetId id = TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.DiscreteTracks);
        using var handle = Assets.Load(AssetRef<TimelineAsset>.From(id));
        Assert.True(handle.IsLoaded, handle.Error);
        return Assert.IsType<TimelineDefinition>(handle.Asset.Timeline);
    }

    // Every clip of the document keys times 0, 1 and 1.5 and covers [0, 2).
    private static void AssertLampAt(float t, PropertyTrackLamp lamp)
    {
        int key =
            t < 1f ? 0
            : t < 1.5f ? 1
            : 2;
        Assert.Equal(new[] { true, false, true }[key], lamp.Lit);
        Assert.Equal(new[] { 3, int.MinValue, int.MaxValue }[key], lamp.Level);
        Assert.Equal(
            new[] { PropertyTrackLampMode.On, PropertyTrackLampMode.Off, PropertyTrackLampMode.Blinking }[key],
            lamp.Mode
        );
        Assert.Equal(new[] { Bright, AssetRef<PropertyTrackGlow>.Empty, Dim }[key], lamp.Glow);
    }
}
