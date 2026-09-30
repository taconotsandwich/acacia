using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The blend coordinator keeps an owner record per (entity, property path) across frames. The
/// first value type to claim or post a property keeps it: a post of another type is dropped and
/// reported once per property per play session. Leaving play mode drops the records without
/// restoring anything.
/// </summary>
public sealed class TimelineBlendOwnershipTests : IDisposable
{
    private const string IntensityPath = "Lamp.Intensity";
    private static readonly EntityRef Lamp = new(new Entity { Bits = 0x0000_0001_0000_0902 });
    private static readonly TrackTypeId IntensityTypeId = new(90311);
    private static readonly TrackTypeId VectorTypeId = new(90312);

    private readonly List<string> _errors = new();
    private readonly Dictionary<EntityRef, float> _intensity = new() { [Lamp] = 3f };
    private readonly Dictionary<EntityRef, Vector3> _vectors = new() { [Lamp] = Vector3.One };

    public TimelineBlendOwnershipTests()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineBlendCoordinator.SetErrorSinkForTests(_errors.Add);
        TimelineRegistry.Reset();
        TimelineRegistry.Register(IntensityTypeId, () => new TimelineStoreBinder<float>(IntensityPath, _intensity));
        TimelineRegistry.Register(VectorTypeId, () => new TimelineStoreBinder<Vector3>(IntensityPath, _vectors));
    }

    public void Dispose()
    {
        TimelineBlendCoordinator.SetErrorSinkForTests(null);
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.ResetForPlayExit();
    }

    [Fact]
    public void PostOfAnotherValueType_IsDroppedAndReportedOncePerProperty()
    {
        var floats = new TimelineStoreBinder<float>(IntensityPath, _intensity);
        var vectors = new TimelineStoreBinder<Vector3>(IntensityPath, _vectors);

        for (int frame = 0; frame < 2; frame++)
        {
            TimelineBlendCoordinator.PostFloat(Lamp, IntensityPath, 10f, 1f, floats);
            TimelineBlendCoordinator.PostVec3(Lamp, IntensityPath, Vector3.UnitX, 1f, vectors);
            TimelineBlendCoordinator.Flush();
        }

        Assert.Equal(new[] { 10f, 10f }, floats.Writes);
        Assert.Empty(vectors.Writes);
        string error = Assert.Single(_errors);
        Assert.Contains("'Lamp.Intensity'", error);
        Assert.Contains("Single", error);
        Assert.Contains("Vector3", error);
    }

    [Fact]
    public void DiscretePostOfAnotherValueType_NeverReplacesTheSelection()
    {
        var bools = new TimelineStoreBinder<bool>("Lamp.Lit", new());
        var ints = new TimelineStoreBinder<int>("Lamp.Lit", new());

        TimelineBlendCoordinator.PostDiscrete(Lamp, "Lamp.Lit", true, 0.2f, bools);
        TimelineBlendCoordinator.PostDiscrete(Lamp, "Lamp.Lit", 4, 0.9f, ints);
        TimelineBlendCoordinator.Flush();

        Assert.Equal(new[] { true }, bools.Writes);
        Assert.Empty(ints.Writes);
        string error = Assert.Single(_errors);
        Assert.Contains("Boolean", error);
        Assert.Contains("Int32", error);
    }

    [Fact]
    public void PlayerOfAnotherValueType_IsDroppedAndTheOwnersOriginalRestores()
    {
        var floats = Play(IntensityTypeId, 10f);
        var vectors = Play(VectorTypeId, Vector3.UnitX);
        Frame(floats, vectors);

        Assert.Equal(10f, _intensity[Lamp]);
        Assert.Equal(Vector3.One, _vectors[Lamp]);
        Assert.Single(_errors);
        vectors.Stop();
        floats.Stop();
        Assert.Equal(3f, _intensity[Lamp]);
        Assert.Equal(Vector3.One, _vectors[Lamp]);
    }

    [Fact]
    public void PlayExitReset_ReportsTheMismatchAgain()
    {
        var floats = new TimelineStoreBinder<float>(IntensityPath, _intensity);
        var vectors = new TimelineStoreBinder<Vector3>(IntensityPath, _vectors);
        TimelineBlendCoordinator.PostFloat(Lamp, IntensityPath, 10f, 1f, floats);
        TimelineBlendCoordinator.PostVec3(Lamp, IntensityPath, Vector3.UnitX, 1f, vectors);

        TimelineBlendCoordinator.ResetForPlayExit();
        TimelineBlendCoordinator.PostFloat(Lamp, IntensityPath, 10f, 1f, floats);
        TimelineBlendCoordinator.PostVec3(Lamp, IntensityPath, Vector3.UnitX, 1f, vectors);

        Assert.Equal(2, _errors.Count);
    }

    [Fact]
    public void PlayExitReset_DropsOwnershipWithoutRestoring()
    {
        var player = Play(IntensityTypeId, 10f);
        Frame(player);

        TimelineBlendCoordinator.ResetForPlayExit();
        Assert.Equal(10f, _intensity[Lamp]);
        player.Stop();

        Assert.Equal(10f, _intensity[Lamp]);
    }

    [Fact]
    public void TargetThatCannotBeReadAtRelease_IsNotWrittenAndReportsNothing()
    {
        var player = Play(IntensityTypeId, 10f);
        Frame(player);
        var binder = (TimelineStoreBinder<float>)player.Binders[0]!;
        // The target was destroyed or lost the component.
        _intensity.Remove(Lamp);

        player.Stop();

        Assert.False(_intensity.ContainsKey(Lamp));
        Assert.Equal(new[] { 10f }, binder.Writes);
        Assert.Empty(_errors);
    }

    [Fact]
    public void UserPostsOwnNothing_SoAPlayerCapturesTheValueTheyWrote()
    {
        var user = new TimelineStoreBinder<float>(IntensityPath, _intensity);
        TimelineBlendCoordinator.PostFloat(Lamp, IntensityPath, 10f, 1f, user);
        TimelineBlendCoordinator.Flush();
        var player = Play(IntensityTypeId, 20f);
        Frame(player);

        player.Stop();

        Assert.Equal(10f, _intensity[Lamp]);
    }

    private static TimelinePlayer Play<T>(TrackTypeId typeId, T value)
    {
        var track = Track("value", typeId);
        track.AddClip(CurveClip("value", 0f, 2f,
            new AnimationCurve<T>(new[] { new Keyframe<T>(0f, value) }, InterpolationMode.Linear)));
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(Asset(4f, new[] { track }), RootBindings(Lamp));
        player.Play();
        return player;
    }

    /// <summary>Tick every player half a second in order, then flush the frame's posts once.</summary>
    private static void Frame(params TimelinePlayer[] players)
    {
        foreach (var player in players)
            player.Tick(0.5f);
        players[0].LateUpdate();
    }
}
