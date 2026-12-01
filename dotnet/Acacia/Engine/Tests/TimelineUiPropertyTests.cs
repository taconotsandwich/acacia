using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TimelineUiPropertyTests : IDisposable
{
    private sealed class MockUiTimelinePort : IUiPropertyTimelinePort
    {
        public readonly Dictionary<string, (ulong Slot, uint Gen)> Elements = new(StringComparer.Ordinal);
        public readonly List<(ulong Slot, uint Gen, string Property, bool Active)> Overrides = new();
        public readonly List<(ulong Slot, uint Gen, string Property, UiPropertyValueKind Kind, Vector4 Value)> Writes =
            new();

        public bool TryResolveElement(EntityRef canvas, string selector, out ulong slot, out uint generation)
        {
            if (Elements.TryGetValue(selector, out var id))
            {
                slot = id.Slot;
                generation = id.Gen;
                return true;
            }
            slot = 0;
            generation = 0;
            return false;
        }

        public void SetTimelineOverride(
            EntityRef canvas, ulong slot, uint generation, string propertyName, bool active) =>
            Overrides.Add((slot, generation, propertyName, active));

        public void WriteLayerValue(
            EntityRef canvas,
            ulong slot,
            uint generation,
            string propertyName,
            UiPropertyValueKind kind,
            float x,
            float y,
            float z,
            float w) =>
            Writes.Add((slot, generation, propertyName, kind, new Vector4(x, y, z, w)));
    }

    public TimelineUiPropertyTests()
    {
        TimelineRegistry.ResetForPlayExit();
        TimelineBlendCoordinator.ResetForTests();
        UiPropertyTimelinePort.SetForTests(null);
    }

    public void Dispose()
    {
        TimelineBlendCoordinator.ResetForTests();
        UiPropertyTimelinePort.SetForTests(null);
    }

    [Fact]
    public void TomlLoaderParsesFloatVector2AndColorUiPropertyTracksAndDrivesPlaybackAndYields()
    {
        var port = new MockUiTimelinePort();
        port.Elements["#card"] = (7, 2);
        UiPropertyTimelinePort.SetForTests(port);

        const string toml = """
            [timeline]
            schema = "acacia.timeline.v1"
            duration = 2.0

            [[timeline.bindings]]
            id = "Canvas"
            kind = "Entity"
            required = true

            [[timeline.tracks]]
            id = "card-opacity"
            name = "Card Opacity"
            type = "UiProperty"
            binding = "Canvas"
            element = "#card"
            property = "opacity"

            [[timeline.tracks.clips]]
            id = "fade"
            start = 0.0
            duration = 1.0
            interpolation = "Linear"
            keyframes = [{ time = 0.0, value = 0.0 }, { time = 1.0, value = 1.0 }]

            [[timeline.tracks]]
            id = "card-translate"
            name = "Card Translate"
            type = "UiProperty"
            binding = "Canvas"
            element = "#card"
            property = "translate"

            [[timeline.tracks.clips]]
            id = "slide"
            start = 0.0
            duration = 1.0
            interpolation = "Linear"
            keyframes = [{ time = 0.0, value = [0.0, 0.0] }, { time = 1.0, value = [100.0, 40.0] }]

            [[timeline.tracks]]
            id = "card-bg"
            name = "Card Color"
            type = "UiProperty"
            binding = "Canvas"
            element = "#card"
            property = "background-color"

            [[timeline.tracks.clips]]
            id = "tint"
            start = 0.0
            duration = 1.0
            interpolation = "Linear"
            keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0, 1.0] }, { time = 1.0, value = [1.0, 0.0, 0.0, 1.0] }]
            """;

        var asset = TimelineTomlText.LoadAsset(toml);
        Assert.Equal(3, asset.Tracks.Count);
        Assert.All(asset.Tracks, track => Assert.Equal(BuiltinTrackTypeId.UiProperty.AsHandle(), track.TypeId));
        Assert.Empty(TimelineValidator.Validate(asset));

        var canvas = new EntityRef(new Entity { Bits = 0x0000_0001_0000_0042 });
        var bindings = new TimelineBindingSet().BindEntity(new TimelineBindingId("Canvas"), canvas);
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(asset, bindings);

        player.Play();
        player.Tick(0.5f);
        player.LateUpdate();

        Assert.Equal(3, port.Overrides.Count(o => o.Active));
        var opWrite = Assert.Single(port.Writes, w => w.Property == "opacity");
        Assert.Equal(UiPropertyValueKind.Float, opWrite.Kind);
        Assert.Equal(0.5f, opWrite.Value.X, 4);

        var trWrite = Assert.Single(port.Writes, w => w.Property == "translate");
        Assert.Equal(UiPropertyValueKind.Vector2, trWrite.Kind);
        Assert.Equal(50f, trWrite.Value.X, 4);
        Assert.Equal(20f, trWrite.Value.Y, 4);

        var bgWrite = Assert.Single(port.Writes, w => w.Property == "background-color");
        Assert.Equal(UiPropertyValueKind.Color, bgWrite.Kind);
        Assert.InRange(bgWrite.Value.X, 0.7f, 0.8f); // midpoint in linear light converted to sRGB
        Assert.Equal(1f, bgWrite.Value.W, 4);

        // Exiting the clip range releases every timeline override cleanly.
        player.Tick(0.75f); // t = 1.25 (past [0, 1))
        player.LateUpdate();
        Assert.Equal(3, port.Overrides.Count(o => !o.Active));
    }

    [Fact]
    public void MultiplePlayersDrivingSameUiPropertyBlendAndOnlyReleaseWhenLastPlayerStops()
    {
        var port = new MockUiTimelinePort();
        port.Elements["#box"] = (11, 3);
        UiPropertyTimelinePort.SetForTests(port);

        TimelineDefinition SingleOpacityTrack(string clipId, float start, float end)
        {
            var clip = new TimelineUiPropertyClip<float>(
                new TimelineClipId(clipId),
                0f,
                2f,
                "#box",
                "opacity",
                new Curve<float>([new(0f, start), new(2f, end)], CurveInterpolation.Linear));
            var track = new TimelineTrack(
                new TimelineTrackId("op"),
                "Opacity",
                BuiltinTrackTypeId.UiProperty.AsHandle(),
                new TimelineBindingId("Canvas"),
                new[] { clip });
            return new TimelineDefinition(
                TimelineDefinition.V1Schema,
                2f,
                new[] { new TimelineBindingSlot(new TimelineBindingId("Canvas"), TimelineBindingKind.Entity, true) },
                new[] { track });
        }

        var canvas = new EntityRef(new Entity { Bits = 0x0000_0001_0000_0099 });
        var bindings = new TimelineBindingSet().BindEntity(new TimelineBindingId("Canvas"), canvas);
        var playerA = TimelineTestPlayers.Create();
        var playerB = TimelineTestPlayers.Create();
        playerA.Weight = 1f;
        playerB.Weight = 3f;
        playerA.SetTimeline(SingleOpacityTrack("a", 0f, 0f), bindings);
        playerB.SetTimeline(SingleOpacityTrack("b", 1f, 1f), bindings);

        playerA.Play();
        playerB.Play();
        playerA.Tick(0.5f);
        playerB.Tick(0.5f);
        playerA.LateUpdate();

        // Override acquired once for shared target.
        Assert.Single(port.Overrides, o => o.Active);
        var write = Assert.Single(port.Writes);
        Assert.Equal(0.75f, write.Value.X, 4);

        // Stopping A keeps timeline override active because B still holds it.
        playerA.Stop();
        Assert.DoesNotContain(port.Overrides, o => !o.Active);

        // Stopping B releases the override cleanly.
        playerB.Stop();
        Assert.Single(port.Overrides, o => !o.Active);
    }
}
