using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// What the editor's timeline panel writes, loaded by the strict runtime loader. The fixture is the
/// text <c>timeline_golden</c> in <c>acacia-timeline-editor</c> writes through the panel's
/// commands and compares, so a change on either side fails one of the two.
/// </summary>
public sealed class TimelineEditorDocumentTests : IDisposable
{
    private readonly Entity _lampEntity = new Entity(0x0000_0001_0000_0302);

    public TimelineEditorDocumentTests()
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
    public void EditorDocument_CoversEveryBuiltinTrackTypeAndValidates()
    {
        TimelineDefinition timeline = LoadFixture();

        foreach (BuiltinTrackTypeId type in Enum.GetValues<BuiltinTrackTypeId>())
            Assert.Contains(timeline.Tracks, track => track.TypeId == type.AsHandle());
        Assert.Empty(
            TimelineValidator
                .Validate(timeline)
                .Where(diagnostic => diagnostic.Severity == TimelineDiagnosticSeverity.Error)
                .Select(diagnostic => $"{diagnostic.Code}: {diagnostic.Message}")
        );
    }

    [Fact]
    public void EditorDocument_KeepsTheTimingAndKeysThePanelWrote()
    {
        var clip = Assert.IsType<TimelineCurveClip<Vector3>>(
            OnlyClip(LoadFixture(), BuiltinTrackTypeId.Transform3DPosition.AsHandle())
        );

        Assert.Equal(2f, clip.SpeedMultiplier);
        Assert.Equal(0.25f, clip.BlendInDuration);
        Assert.Equal(CurveExtrapolation.Clamp, clip.PostExtrapolation);
        Assert.Equal(new[] { 0f, 0.5f, 1f }, clip.Curve.Keys.Select(key => key.Time));
    }

    [Fact]
    public void EditorDocument_Keeps2DTracksOnTheirOwnValueTypes()
    {
        TimelineDefinition timeline = LoadFixture();

        Assert.IsType<TimelineCurveClip<Vector2>>(
            OnlyClip(timeline, BuiltinTrackTypeId.Transform2DPosition.AsHandle())
        );
        Assert.IsType<TimelineCurveClip<float>>(OnlyClip(timeline, BuiltinTrackTypeId.Transform2DRotation.AsHandle()));
        Assert.IsType<TimelineCurveClip<Vector2>>(OnlyClip(timeline, BuiltinTrackTypeId.Transform2DScale.AsHandle()));
    }

    [Fact]
    public void Transform2DTracks_CreateBindersOfTheirOwnProperties()
    {
        Assert.Equal("Transform2D.LocalPosition", Binder<Vector2>(BuiltinTrackTypeId.Transform2DPosition).PropertyPath);
        Assert.Equal("Transform2D.LocalRotation", Binder<float>(BuiltinTrackTypeId.Transform2DRotation).PropertyPath);
        Assert.Equal("Transform2D.LocalScale", Binder<Vector2>(BuiltinTrackTypeId.Transform2DScale).PropertyPath);
    }

    [Fact]
    public void EditorDocument_TypesAPropertyTrackFromItsFirstKey()
    {
        TimelineDefinition timeline = LoadFixture();

        var keyed = Assert.IsType<TimelineCurveClip<float>>(OnlyClip(timeline, LampIntensityTrack.AcaciaTrackTypeId));
        Assert.Equal(0.5f, Assert.Single(keyed.Curve.Keys).Value);
        var unkeyed = Assert.IsType<TimelineCurveClip<Vector2>>(OnlyClip(timeline, LampOffsetTrack.AcaciaTrackTypeId));
        Assert.Empty(unkeyed.Curve.Keys);
    }

    [Fact]
    public void EditorDocument_BindsItsMarkerAndKeepsThePayload()
    {
        TimelineDefinition timeline = LoadFixture();

        TimelineMarker marker = Assert.Single(timeline.Markers);
        Assert.Equal(3f, marker.Time);
        Assert.Equal(new TimelineBindingId("Marked"), marker.BindingId);
        Assert.Equal("door", marker.Payload["cue"]);
        Assert.Contains(timeline.Bindings, binding => binding.Id == marker.BindingId);
    }

    [Fact]
    public void ADocumentWhoseLastEntriesWereRemoved_LoadsWithNoLists()
    {
        TimelineDefinition timeline = TimelineRuntimeLoadTests.AssertLoadsLikeTomlText(
            """
            type = "acacia.timeline.timeline"
            schema = "acacia.timeline"
            duration = 8
            """
        );

        Assert.Empty(timeline.Tracks);
        Assert.Empty(timeline.Bindings);
        Assert.Empty(timeline.Markers);
        Assert.Empty(TimelineValidator.Validate(timeline));
    }

    [Fact]
    public void AClipWithNoKeys_LeavesItsPropertyAloneWhileAKeyedClipPlays()
    {
        var lamp = new PropertyTrackLamp { Intensity = 3f, Lit = true };
        PropertyTrackLamps.Placed[_lampEntity] = lamp;
        TimelineDefinition timeline = TimelineRuntimeLoadTests.AssertLoadsLikeTomlText(
            """
            type = "acacia.timeline.timeline"
            schema = "acacia.timeline"
            duration = 2

            [[bindings]]
            id = "Lamp"
            kind = "Entity"
            required = true

            [[tracks]]
            id = "track-intensity"
            name = "Intensity"
            type = "Acacia.Engine.Tests.LampIntensityTrack"
            binding = "Lamp"

            [[tracks.clips]]
            id = "clip-intensity"
            start = 0
            duration = 2
            keyframes = []

            [[tracks]]
            id = "track-lit"
            name = "Lit"
            type = "Acacia.Engine.Tests.LampLitTrack"
            binding = "Lamp"

            [[tracks.clips]]
            id = "clip-lit"
            start = 0
            duration = 2
            keyframes = []

            [[tracks]]
            id = "track-offset"
            name = "Offset"
            type = "Acacia.Engine.Tests.LampOffsetTrack"
            binding = "Lamp"

            [[tracks.clips]]
            id = "clip-offset"
            start = 0
            duration = 2
            keyframes = [
                { time = 0, value = [0, 0] },
                { time = 2, value = [2, 4] },
            ]
            """
        );
        Assert.Empty(TimelineValidator.Validate(timeline));

        TimelinePlayer player = TimelineTestPlayers.Create();
        player.SetTimeline(timeline, new TimelineBindingSet().BindEntity(new TimelineBindingId("Lamp"), _lampEntity));
        player.Play();
        player.Tick(1f);
        ((ILateUpdate)player).LateUpdate();

        Assert.Equal(3f, lamp.Intensity);
        Assert.True(lamp.Lit);
        Assert.Equal(new Vector2(1f, 2f), lamp.Offset);
    }

    [Fact]
    public void AnOverrideClipWithNoKeys_WritesNoParameter()
    {
        var writes = new List<float>();
        var binder = new AnimationOverrideBinder((_, _) => 2f, (_, _, value) => writes.Add(value));
        var curve = new Curve<float>(Array.Empty<CurveKey<float>>(), CurveInterpolation.Linear);

        binder.Evaluate(
            _lampEntity,
            new TimelineAnimationOverrideClip(new TimelineClipId("clip"), 0f, 1f, curve, "Speed"),
            0.5f,
            0.5f
        );

        Assert.Empty(writes);
    }

    private static TimelineDefinition LoadFixture() =>
        TimelineRuntimeLoadTests.AssertLoadsLikeTomlText(
            File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "Fixtures", "timeline_every_track_type.acaciadata"))
        );

    private static TimelineClip OnlyClip(TimelineDefinition timeline, TrackTypeId type) =>
        Assert.Single(Assert.Single(timeline.Tracks, track => track.TypeId == type).Clips);

    private static ITrackBinder<T> Binder<T>(BuiltinTrackTypeId type)
    {
        Assert.True(TimelineRegistry.TryCreate(type.AsHandle(), out var binder));
        return Assert.IsAssignableFrom<ITrackBinder<T>>(binder);
    }
}
