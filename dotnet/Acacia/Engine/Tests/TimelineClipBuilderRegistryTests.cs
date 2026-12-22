using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests the loader-extension hook that lets plugins ship custom track types with their own
/// typed clip subclasses. Verifies registration, lookup, reserved built-in names,
/// and that values flow end-to-end through TimelineTomlText -> custom builder -> sampler.
/// </summary>
public class TimelineClipBuilderRegistryTests
{
    private const float Tol = 1e-5f;
    private static readonly TrackTypeId CustomVec3TrackId = new(uint.MaxValue - 321);

    private sealed class CustomVec3Binder : ITrackBinder<Vector3>
    {
        public readonly List<Vector3> Applies = new();
        public string PropertyPath => "Custom.Vec3";

        public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime) { }

        public void Apply(Entity entity, Vector3 value) => Applies.Add(value);
    }

    [Fact]
    public void Loader_RoutesCustomTrackTypeThroughRegisteredTrackReader()
    {
        TimelineRegistry.Reset();
        var binder = new CustomVec3Binder();

        TimelineRegistry.RegisterTrack<TimelineCurveClip<Vector3>, CustomVec3Binder>(
            "MyVec3Track",
            CustomVec3TrackId,
            static (id, start, duration, trackEntry, clipEntry) =>
            {
                Assert.Equal("custom data", trackEntry["custom_setting"]);
                var interp = TimelineTomlReaders.ReadInterpolationMode(clipEntry);
                var keyframes = TimelineTomlReaders.ReadTableList(clipEntry, "keyframes");
                var typed = new List<CurveKey<Vector3>>();
                foreach (var k in keyframes)
                {
                    float t = TimelineTomlReaders.ReadFloat(k, "time");
                    var v = TimelineTomlReaders.ReadVector3(k, "value");
                    typed.Add(new CurveKey<Vector3>(t, v));
                }
                return new TimelineCurveClip<Vector3>(id, start, duration, new Curve<Vector3>(typed, interp));
            }
        );
        TimelineRegistry.Register("MyVec3Track", CustomVec3TrackId, () => binder);

        var asset = TimelineTomlText.LoadAsset(
            """
            [timeline]
            schema = "acacia.timeline"
            duration = 1.0

            [[timeline.bindings]]
            id = "Root"
            kind = "Entity"
            required = true

            [[timeline.tracks]]
            id = "custom"
            name = "Custom"
            type = "MyVec3Track"
            binding = "Root"
            custom_setting = "custom data"

            [[timeline.tracks.clips]]
            id = "move"
            start = 0.0
            duration = 1.0
            interpolation = "Linear"

            [[timeline.tracks.clips.keyframes]]
            time = 0.0
            value = [0.0, 0.0, 0.0]

            [[timeline.tracks.clips.keyframes]]
            time = 1.0
            value = [4.0, 5.0, 6.0]
            """
        );

        var clip = Assert.IsType<TimelineCurveClip<Vector3>>(asset.Tracks[0].Clips[0]);
        Assert.Equal(CustomVec3TrackId, asset.Tracks[0].TypeId);
        Assert.Equal(0f, clip.StartTime);
        Assert.Equal(1f, clip.Duration);
        Assert.Equal(new Vector3(4f, 5f, 6f), clip.Curve.Keys[1].Value);

        // And the curve actually samples correctly through the binder layer.
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(asset, RootBindings());
        player.Play();
        player.Tick(0.5f);
        ((ILateUpdate)player).LateUpdate();

        var sampled = Assert.Single(binder.Applies);
        Assert.Equal(2f, sampled.X, Tol);
    }

    [Fact]
    public void RegisterTrack_NullReader_Throws()
    {
        TimelineRegistry.Reset();
        Assert.Throws<ArgumentNullException>(() =>
            TimelineRegistry.RegisterTrack<TimelineClip, CustomVec3Binder>("MyTrack", CustomVec3TrackId, null!)
        );
    }

    [Fact]
    public void RegisterTrack_BuiltInTrackTypeName_Throws()
    {
        TimelineRegistry.Reset();
        Assert.Throws<ArgumentException>(() =>
            TimelineRegistry.RegisterTrack<TimelineClip, CustomVec3Binder>(
                "Transform3DPosition",
                CustomVec3TrackId,
                static (id, start, duration, _, _) => new TimelineClip(id, start, duration)
            )
        );
    }

    [Fact]
    public void Loader_NoRegisteredBuilder_UsesBuiltinSwitch()
    {
        TimelineRegistry.Reset();

        // No builder registered for "Transform3DPosition"; the built-in switch handles it.
        var asset = TimelineTomlText.LoadAsset(
            """
            [timeline]
            schema = "acacia.timeline"
            duration = 1.0

            [[timeline.bindings]]
            id = "Root"
            kind = "Entity"
            required = true

            [[timeline.tracks]]
            id = "position"
            name = "P"
            type = "Transform3DPosition"
            binding = "Root"

            [[timeline.tracks.clips]]
            id = "move"
            start = 0.0
            duration = 1.0

            [[timeline.tracks.clips.keyframes]]
            time = 0.0
            value = [0.0, 0.0, 0.0]

            [[timeline.tracks.clips.keyframes]]
            time = 1.0
            value = [1.0, 1.0, 1.0]
            """
        );
        Assert.IsType<TimelineCurveClip<Vector3>>(asset.Tracks[0].Clips[0]);
    }
}
