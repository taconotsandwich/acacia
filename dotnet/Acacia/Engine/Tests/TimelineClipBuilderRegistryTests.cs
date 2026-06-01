using System.Numerics;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests the loader-extension hook that lets plugins ship custom track types with their own
/// typed clip subclasses. Verifies registration, lookup, ordering vs the built-in switch,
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
        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }
        public void Apply(EntityRef entity, Vector3 value) => Applies.Add(value);
    }

    // ---------------------------------------------------------------------
    // Registry plumbing
    // ---------------------------------------------------------------------

    [Fact]
    public void Register_StoresAndRetrievesBuilder()
    {
        TimelineClipBuilderRegistry.ResetForTests();
        TimelineClipBuilder builder = (s, d, _, _) => new TimelineClip(s, d);
        TimelineClipBuilderRegistry.Register("MyTrack", builder);

        Assert.True(TimelineClipBuilderRegistry.IsRegistered("MyTrack"));
        Assert.True(TimelineClipBuilderRegistry.TryGet("MyTrack", out var found));
        Assert.Same(builder, found);
    }

    [Fact]
    public void Register_NullArgs_Throws()
    {
        TimelineClipBuilderRegistry.ResetForTests();
        Assert.Throws<ArgumentException>(() => TimelineClipBuilderRegistry.Register("", (s, d, _, _) => new TimelineClip(s, d)));
        Assert.Throws<ArgumentNullException>(() => TimelineClipBuilderRegistry.Register("X", null!));
    }

    [Fact]
    public void Unregister_RemovesBuilder()
    {
        TimelineClipBuilderRegistry.ResetForTests();
        TimelineClipBuilderRegistry.Register("X", (s, d, _, _) => new TimelineClip(s, d));
        TimelineClipBuilderRegistry.Unregister("X");
        Assert.False(TimelineClipBuilderRegistry.IsRegistered("X"));
    }

    // ---------------------------------------------------------------------
    // Custom track type produces the typed clip the plugin wants
    // ---------------------------------------------------------------------

    [Fact]
    public void Loader_RoutesCustomTrackTypeThroughRegisteredBuilder()
    {
        TimelineClipBuilderRegistry.ResetForTests();
        TimelineRegistry.Reset();
        var binder = new CustomVec3Binder();
        TimelineRegistry.Register("MyVec3Track", CustomVec3TrackId, () => binder);

        // Register a builder that constructs TimelineCurveClip<Vector3> for a custom track
        // type. The TOML schema names this track "MyVec3Track" -- no built-in equivalent.
        TimelineClipBuilderRegistry.Register("MyVec3Track", static (start, duration, _, clipEntry) =>
        {
            var interp = TimelineTomlReaders.ReadInterpolationMode(clipEntry);
            var keyframes = TimelineTomlReaders.ReadTableList(clipEntry, "keyframes");
            var typed = new List<Keyframe<Vector3>>();
            foreach (var k in keyframes)
            {
                float t = TimelineTomlReaders.ReadFloat(k, "time");
                var v = TimelineTomlReaders.ReadVector3(k, "value");
                typed.Add(new Keyframe<Vector3>(t, v));
            }
            return new TimelineCurveClip<Vector3>(
                start, duration, new AnimationCurve<Vector3>(typed, interp));
        });

        var asset = TimelineTomlText.LoadAsset("""
            [timeline]
            duration = 1.0

            [[timeline.tracks]]
            name = "Custom"
            type = "MyVec3Track"
            target = "."

            [[timeline.tracks.clips]]
            start = 0.0
            duration = 1.0
            interpolation = "Linear"

            [[timeline.tracks.clips.keyframes]]
            time = 0.0
            value = [0.0, 0.0, 0.0]

            [[timeline.tracks.clips.keyframes]]
            time = 1.0
            value = [4.0, 5.0, 6.0]
            """);

        var clip = Assert.IsType<TimelineCurveClip<Vector3>>(asset.Tracks[0].Clips[0]);
        Assert.Equal(CustomVec3TrackId, asset.Tracks[0].TypeId);
        Assert.Equal(0f, clip.StartTime);
        Assert.Equal(1f, clip.Duration);
        Assert.Equal(new Vector3(4f, 5f, 6f), clip.Curve.Keyframes[1].Value);

        // And the curve actually samples correctly through the binder layer.
        var player = new TimelinePlayer { Timeline = asset };
        player.Play();
        player.Tick(0.5f);
        player.LateUpdate();

        var sampled = Assert.Single(binder.Applies);
        Assert.Equal(2f, sampled.X, Tol);
    }

    [Fact]
    public void Loader_RegisteredBuilderOverridesBuiltinTrackType()
    {
        TimelineClipBuilderRegistry.ResetForTests();

        // Override the built-in "Activation" track type with a custom builder that produces
        // a plain TimelineClip instead. This is the editor-extension escape hatch.
        TimelineClipBuilderRegistry.Register("Activation", static (start, duration, _, _) =>
            new TimelineClip(start, duration));

        var asset = TimelineTomlText.LoadAsset("""
            [timeline]
            duration = 2.0
            [[timeline.tracks]]
            name = "X"
            type = "Activation"
            [[timeline.tracks.clips]]
            start = 0.0
            duration = 1.0
            """);

        var clip = asset.Tracks[0].Clips[0];
        Assert.IsType<TimelineClip>(clip);
        Assert.IsNotType<TimelineActivationClip>(clip);
    }

    [Fact]
    public void Loader_NoRegisteredBuilder_FallsBackToBuiltinSwitch()
    {
        TimelineClipBuilderRegistry.ResetForTests();

        // No builder registered for "TransformPosition" -- the built-in switch handles it.
        var asset = TimelineTomlText.LoadAsset("""
            [timeline]
            duration = 1.0
            [[timeline.tracks]]
            name = "P"
            type = "TransformPosition"
            target = "."
            [[timeline.tracks.clips]]
            start = 0.0
            duration = 1.0
            [[timeline.tracks.clips.keyframes]]
            time = 0.0
            value = [0.0, 0.0, 0.0]
            [[timeline.tracks.clips.keyframes]]
            time = 1.0
            value = [1.0, 1.0, 1.0]
            """);
        Assert.IsType<TimelineCurveClip<Vector3>>(asset.Tracks[0].Clips[0]);
    }
}
