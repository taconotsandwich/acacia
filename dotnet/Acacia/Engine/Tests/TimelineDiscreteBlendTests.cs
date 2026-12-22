using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Discrete values (bool, int, enums and asset references) are selected, not blended: among the
/// posts for one property the highest weight wins, an equal weight goes to the later post, and the
/// winner applies through its own binder. Player weights, clip blend ramps and extrapolation set
/// those weights like they do for blended values.
/// </summary>
/// <remarks>
/// The recording binder's <c>Evaluate</c> only counts calls, so a value reaches it only through a
/// post to <see cref="TimelineBlendCoordinator"/>.
/// </remarks>
public class TimelineDiscreteBlendTests
{
    private const string ModePath = "Test.Mode";
    private const PropertyTrackLampMode On = PropertyTrackLampMode.On;
    private const PropertyTrackLampMode Blinking = PropertyTrackLampMode.Blinking;
    private static readonly AssetRef<PropertyTrackGlow> Bright = AssetRef<PropertyTrackGlow>.Parse(
        "5f0c6a52-3d1e-4b8a-9c47-2e61d0f3a9b1"
    );

    private sealed class RecordingBinder<T> : ITrackBinder<T>
    {
        public readonly List<T> Applied = new();
        public int Evaluations;

        public string PropertyPath => "Test." + typeof(T).Name;

        public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime) => Evaluations++;

        public void Apply(Entity entity, T value) => Applied.Add(value);
    }

    // ---------------------------------------------------------------------
    // Coordinator-level selection
    // ---------------------------------------------------------------------

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void PostDiscrete_HighestWeightWinsThroughItsOwnBinder(bool heavierFirst)
    {
        TimelineBlendCoordinator.ResetForTests();
        var heavy = new RecordingBinder<PropertyTrackLampMode>();
        var light = new RecordingBinder<PropertyTrackLampMode>();

        if (heavierFirst)
            TimelineBlendCoordinator.PostDiscrete(default, ModePath, On, 0.7f, heavy);
        TimelineBlendCoordinator.PostDiscrete(default, ModePath, Blinking, 0.3f, light);
        if (!heavierFirst)
            TimelineBlendCoordinator.PostDiscrete(default, ModePath, On, 0.7f, heavy);
        TimelineBlendCoordinator.Flush();

        Assert.Equal(new[] { On }, heavy.Applied);
        Assert.Empty(light.Applied);
    }

    [Fact]
    public void PostDiscrete_EqualWeight_GoesToTheLaterPost()
    {
        TimelineBlendCoordinator.ResetForTests();
        var earlier = new RecordingBinder<int>();
        var later = new RecordingBinder<int>();

        TimelineBlendCoordinator.PostDiscrete(default, ModePath, 1, 0.5f, earlier);
        TimelineBlendCoordinator.PostDiscrete(default, ModePath, 2, 0.5f, later);
        TimelineBlendCoordinator.Flush();

        Assert.Empty(earlier.Applied);
        Assert.Equal(new[] { 2 }, later.Applied);
    }

    [Theory]
    [InlineData(0f)]
    [InlineData(-1f)]
    public void PostDiscrete_WeightNotAboveZero_WritesNothing(float weight)
    {
        TimelineBlendCoordinator.ResetForTests();
        var held = new RecordingBinder<bool>();
        var ignored = new RecordingBinder<bool>();

        TimelineBlendCoordinator.PostDiscrete(default, ModePath, true, weight, ignored);
        Assert.Equal(0, TimelineBlendCoordinator.PendingPoolCount);

        // Nor does it displace a held selection, however light.
        TimelineBlendCoordinator.PostDiscrete(default, ModePath, false, 0.2f, held);
        TimelineBlendCoordinator.PostDiscrete(default, ModePath, true, weight, ignored);
        TimelineBlendCoordinator.Flush();

        Assert.Equal(new[] { false }, held.Applied);
        Assert.Empty(ignored.Applied);
    }

    [Fact]
    public void PostDiscrete_LeavesAContinuousPostOnAnotherPathOfTheEntityBlending()
    {
        TimelineBlendCoordinator.ResetForTests();
        var mode = new RecordingBinder<PropertyTrackLampMode>();
        var intensity = new RecordingBinder<float>();

        TimelineBlendCoordinator.PostFloat(default, "Test.Intensity", 2f, 0.7f, intensity);
        TimelineBlendCoordinator.PostDiscrete(default, ModePath, On, 0.7f, mode);
        TimelineBlendCoordinator.PostFloat(default, "Test.Intensity", 4f, 0.3f, intensity);
        TimelineBlendCoordinator.PostDiscrete(default, ModePath, Blinking, 0.3f, mode);
        TimelineBlendCoordinator.Flush();

        // (2 * 0.7 + 4 * 0.3) / (0.7 + 0.3) = 2.6
        Assert.Equal(2.6f, Assert.Single(intensity.Applied), 1e-5f);
        Assert.Equal(new[] { On }, mode.Applied);
    }

    // ---------------------------------------------------------------------
    // Player integration
    // ---------------------------------------------------------------------

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void TwoPlayers_HeavierPlayerWinsInEitherTickOrder(bool heavierTicksFirst)
    {
        TrackTypeId id = RegisterRecording<PropertyTrackLampMode>(71011);
        TimelinePlayer heavy = PlayConstant(id, On, weight: 0.7f);
        TimelinePlayer light = PlayConstant(id, Blinking, weight: 0.3f);

        TickAll(0.5f, heavierTicksFirst ? new[] { heavy, light } : new[] { light, heavy });

        Assert.Equal(new[] { On }, Recorder<PropertyTrackLampMode>(heavy).Applied);
        Assert.Empty(Recorder<PropertyTrackLampMode>(light).Applied);
    }

    [Fact]
    public void TwoPlayers_EqualWeight_TheLaterTickedPlayerWins()
    {
        TrackTypeId id = RegisterRecording<AssetRef<PropertyTrackGlow>>(71012);
        TimelinePlayer first = PlayConstant(id, Bright, weight: 0.5f);
        TimelinePlayer second = PlayConstant(id, AssetRef<PropertyTrackGlow>.Empty, weight: 0.5f);

        TickAll(0.5f, first, second);
        TickAll(0.5f, second, first);

        Assert.Equal(new[] { Bright }, Recorder<AssetRef<PropertyTrackGlow>>(first).Applied);
        Assert.Equal(
            new[] { AssetRef<PropertyTrackGlow>.Empty },
            Recorder<AssetRef<PropertyTrackGlow>>(second).Applied
        );
    }

    [Fact]
    public void ZeroWeightPlayer_WritesNothing()
    {
        TrackTypeId id = RegisterRecording<bool>(71013);
        TimelinePlayer silent = PlayConstant(id, true, weight: 0f);

        TickAll(0.5f, silent);

        RecordingBinder<bool> binder = Recorder<bool>(silent);
        Assert.Empty(binder.Applied);
        Assert.Equal(0, binder.Evaluations);
        Assert.Equal(0, TimelineBlendCoordinator.PendingPoolCount);
    }

    [Fact]
    public void OnePlayer_CrossfadeSwitchesAtTheCrossover()
    {
        TrackTypeId id = RegisterRecording<PropertyTrackLampMode>(71014);
        var outgoing = CurveClip("outgoing", 0f, 2f, Stepped(On));
        outgoing.BlendOutDuration = 1f;
        var incoming = CurveClip("incoming", 1f, 2f, Stepped(Blinking));
        incoming.BlendInDuration = 1f;
        var track = Track("lamp", id);
        track.AddClip(outgoing);
        track.AddClip(incoming);
        TimelinePlayer player = Play(Asset(3f, new[] { track }), weight: 1f);

        // Times 0.5, 1.25, 1.5, 1.75 and 2.5. Across the overlap the outgoing clip weighs 0.75,
        // 0.5 and 0.25; at the tie the incoming clip, posted second, wins.
        foreach (float delta in new[] { 0.5f, 0.75f, 0.25f, 0.25f, 0.75f })
            TickAll(delta, player);

        Assert.Equal(new[] { On, On, Blinking, Blinking, Blinking }, Recorder<PropertyTrackLampMode>(player).Applied);
    }

    [Fact]
    public void ExtrapolatingClip_HoldsItsEdgeKeysOutsideItsRange()
    {
        TrackTypeId id = RegisterRecording<PropertyTrackLampMode>(71015);
        var clip = CurveClip(
            "blink",
            0.5f,
            1f,
            new Curve<PropertyTrackLampMode>(
                new[]
                {
                    new CurveKey<PropertyTrackLampMode>(0f, On),
                    new CurveKey<PropertyTrackLampMode>(0.5f, Blinking),
                },
                CurveInterpolation.Step
            )
        );
        clip.PreExtrapolation = CurveExtrapolation.Clamp;
        clip.PostExtrapolation = CurveExtrapolation.Clamp;
        var track = Track("lamp", id);
        track.AddClip(clip);
        TimelinePlayer player = Play(Asset(3f, new[] { track }), weight: 1f);

        // Times 0.25 (before the clip), 1.0 (its second key) and 2.0 (after it).
        foreach (float delta in new[] { 0.25f, 0.75f, 1f })
            TickAll(delta, player);

        Assert.Equal(new[] { On, Blinking, Blinking }, Recorder<PropertyTrackLampMode>(player).Applied);
    }

    // ---------------------------------------------------------------------
    // Helpers
    // ---------------------------------------------------------------------

    private static TrackTypeId RegisterRecording<T>(uint value)
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        var id = new TrackTypeId(value);
        TimelineRegistry.Register<RecordingBinder<T>>(id);
        return id;
    }

    private static TimelinePlayer PlayConstant<T>(TrackTypeId id, T value, float weight)
    {
        var track = Track("lamp", id);
        track.AddClip(CurveClip("hold", 0f, 2f, Stepped(value)));
        return Play(Asset(2f, new[] { track }), weight);
    }

    private static TimelinePlayer Play(TimelineDefinition timeline, float weight)
    {
        var player = TimelineTestPlayers.Create(weight: weight);
        player.SetTimeline(timeline, RootBindings());
        player.Play();
        return player;
    }

    private static Curve<T> Stepped<T>(T value) => new(new[] { new CurveKey<T>(0f, value) }, CurveInterpolation.Step);

    /// <summary>Tick every player in order, then flush the frame's posts once.</summary>
    private static void TickAll(float delta, params TimelinePlayer[] players)
    {
        foreach (var player in players)
            player.Tick(delta);
        ((ILateUpdate)players[0]).LateUpdate();
    }

    private static RecordingBinder<T> Recorder<T>(TimelinePlayer player) => (RecordingBinder<T>)player.Binders[0]!;
}
