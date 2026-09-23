using Acacia.Engine.Animation;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Regression coverage for per-player binder state. Tracks are shared authored data, so every
/// <see cref="TimelinePlayer"/> creates its own binders: spawned prefabs, animation override
/// snapshots, and validation of one player never leak into another player driving the same
/// <see cref="TimelineAsset"/>.
/// </summary>
/// <remarks>
/// Spawning a prefab and capturing an animator parameter need the live engine, so the control
/// and override tests seed the binder-owned state directly and drive only the exit paths that
/// stay on the managed side.
/// </remarks>
public class TimelinePlayerIsolationTests
{
    private static readonly TimelineBindingId PrefabBindingId = new("Prefab");

    private sealed class ValidatingBinder : ITrackBinder
    {
        public string? Rejection { get; set; }
        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }
        public string? ValidateClip(TimelineClip clip) => Rejection;
    }

    private static TimelinePlayer Player(TimelineAsset asset)
    {
        var player = new TimelinePlayer();
        player.SetTimeline(asset, RootBindings());
        return player;
    }

    [Fact]
    public void TwoPlayersOnOneAsset_CreateDistinctBinders()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(70001);
        TimelineRegistry.Register<ValidatingBinder>(id);
        var asset = Asset(1f, new[] { Track("T", id) });

        var binderA = Assert.Single(Player(asset).Binders);
        var binderB = Assert.Single(Player(asset).Binders);

        Assert.IsType<ValidatingBinder>(binderA);
        Assert.IsType<ValidatingBinder>(binderB);
        Assert.NotSame(binderA, binderB);
    }

    [Fact]
    public void ControlSpawn_AnotherPlayersExitAndStop_KeepThisPlayersSpawn()
    {
        TimelineRegistry.Reset();
        var id = BuiltinTrackTypeId.Control.AsHandle();
        TimelineRegistry.Register<ControlTrackBinder>(id);
        var clip = new TimelineControlClip(
            new TimelineClipId("Spawn"), 0f, 1f, PrefabBindingId, TimelineControlMode.SpawnPrefab);
        var track = Track("Control", id);
        track.AddClip(clip);
        var asset = Asset(
            2f,
            new[] { track },
            bindings: new[]
            {
                RootBindingSlot,
                new TimelineBindingSlot(PrefabBindingId, TimelineBindingKind.Asset, Required: true),
            });
        var playerA = Player(asset);
        var playerB = Player(asset);
        var binderA = (ControlTrackBinder)playerA.Binders[0]!;
        var binderB = (ControlTrackBinder)playerB.Binders[0]!;

        // World.Spawn needs the live engine; stand in for player A's successful clip enter.
        var spawnA = new Node(new Entity { Bits = 0x0000000100000030UL });
        binderA.SpawnedPrefabs[clip.Id] = spawnA;

        playerB.ProcessClipLifecycleCrossings(0.5f, 1.5f);  // crosses the clip's exit
        playerB.Stop();

        Assert.Same(spawnA, binderA.SpawnedPrefabs[clip.Id]);
        Assert.Empty(binderB.SpawnedPrefabs);
    }

    [Fact]
    public void OverrideSnapshots_StayWithThePlayerThatCapturedThem()
    {
        TimelineRegistry.Reset();
        var id = BuiltinTrackTypeId.AnimationOverride.AsHandle();
        TimelineRegistry.Register<AnimationOverrideBinder>(id);
        var curve = new AnimationCurve<float>(new[] { new Keyframe<float>(0f, 5f) }, InterpolationMode.Linear);
        var clip = AnimationOverrideClip("Override", 0f, 1f, curve, "Speed");
        var track = Track("Override", id);
        track.AddClip(clip);
        var asset = Asset(2f, new[] { track });
        var playerA = Player(asset);
        var playerB = Player(asset);
        var binderA = (AnimationOverrideBinder)playerA.Binders[0]!;
        var binderB = (AnimationOverrideBinder)playerB.Binders[0]!;

        // Capturing needs a live Animator3D; stand in for each player's successful clip enter.
        binderA.Snapshots[clip.Id] = 1f;
        binderB.Snapshots[clip.Id] = 2f;

        // Player A's exit consumes its own snapshot; the restore itself fails without an animator.
        var ex = Assert.Throws<InvalidOperationException>(
            () => playerA.ProcessClipLifecycleCrossings(0.5f, 1.5f));
        Assert.Contains("target is empty", ex.Message);

        Assert.Empty(binderA.Snapshots);
        Assert.Equal(2f, binderB.Snapshots[clip.Id]);
    }

    [Fact]
    public void PlayerValidate_UsesThatPlayersBinders()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(70002);
        TimelineRegistry.Register<ValidatingBinder>(id);
        var track = Track("T", id);
        track.AddClip(ActivationClip("clip", 0f, 1f));
        var asset = Asset(1f, new[] { track });
        var playerA = Player(asset);
        var playerB = Player(asset);
        ((ValidatingBinder)playerA.Binders[0]!).Rejection = "rejected by player A";

        var error = Assert.Single(playerA.Validate(), d => d.Code == "InvalidPropertyClip");
        Assert.Contains("rejected by player A", error.Message);
        Assert.DoesNotContain(playerB.Validate(), d => d.Code == "InvalidPropertyClip");
        // Validation without a player creates fresh binders through the registry.
        Assert.DoesNotContain(TimelineValidator.Validate(asset), d => d.Code == "InvalidPropertyClip");
    }

    [Fact]
    public void Validate_BinderListNotMatchingTracks_Throws()
    {
        var asset = Asset(1f, new[] { Track("T", new TrackTypeId(70003)) });
        Assert.Throws<ArgumentException>(() => TimelineValidator.Validate(asset, Array.Empty<ITrackBinder?>()));
    }

    [Fact]
    public void Registry_FactoryReturningAnIssuedBinder_Throws()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(70004);
        var shared = new ValidatingBinder();
        TimelineRegistry.Register(id, () => shared);

        Assert.True(TimelineRegistry.TryCreate(id, out var first));
        Assert.Same(shared, first);
        var ex = Assert.Throws<InvalidOperationException>(() => TimelineRegistry.TryCreate(id, out _));
        Assert.Contains("new binder instance", ex.Message);
    }

    [Fact]
    public void SecondPlayer_OnSharedInstanceFactory_ThrowsWithoutAssigningTheTimeline()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(70005);
        var shared = new ValidatingBinder();
        TimelineRegistry.Register(id, () => shared);
        var asset = Asset(1f, new[] { Track("T", id) });
        Player(asset);

        var second = new TimelinePlayer();
        Assert.Throws<InvalidOperationException>(() => second.SetTimeline(asset, RootBindings()));
        Assert.Null(second.Timeline);
        Assert.Empty(second.Binders);
    }
}
