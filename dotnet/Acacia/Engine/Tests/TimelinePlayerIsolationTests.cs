using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Regression coverage for per-player binder state. Tracks are shared authored data, so every
/// <see cref="TimelinePlayer"/> creates its own binders: spawned prefabs, animation override
/// snapshots, and validation of one player never leak into another player driving the same
/// <see cref="TimelineDefinition"/>.
/// </summary>
/// <remarks>
/// Spawning a prefab and reading an animator parameter need the live engine, so the control
/// and override tests give their binders stand-ins for those calls.
/// </remarks>
public class TimelinePlayerIsolationTests
{
    private static readonly TimelineBindingId PrefabBindingId = new("Prefab");
    private static readonly EntityRef EntityA = new(new Entity { Bits = 0x0000_0001_0000_0901 });
    private static readonly EntityRef EntityB = new(new Entity { Bits = 0x0000_0001_0000_0902 });

    private sealed class ValidatingBinder : ITrackBinder
    {
        public string? Rejection { get; set; }

        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }

        public string? ValidateClip(TimelineClip clip) => Rejection;
    }

    private static TimelinePlayer Player(TimelineDefinition asset, TimelineBindingSet? bindings = null)
    {
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(asset, bindings ?? RootBindings());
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
        ulong nextSpawn = 0x0000_0001_0000_0030;
        var destroyed = new List<Node>();
        TimelineRegistry.Register(id, () =>
            new ControlTrackBinder(
                _ => true,
                (_, _) => { },
                _ => new Node(new Entity { Bits = nextSpawn++ }),
                destroyed.Add
            )
        );
        var clip = new TimelineControlClip(
            new TimelineClipId("Spawn"),
            0f,
            1f,
            PrefabBindingId,
            TimelineControlMode.SpawnPrefab
        );
        var track = Track("Control", id);
        track.AddClip(clip);
        var asset = Asset(
            2f,
            new[] { track },
            bindings: new[]
            {
                RootBindingSlot,
                new TimelineBindingSlot(PrefabBindingId, TimelineBindingKind.Asset, Required: true),
            }
        );
        var bindings = RootBindings()
            .BindAsset(PrefabBindingId, AssetRef<NodeAsset>.Parse("6f9619ff-8b86-d011-b42d-00cf4fc964ff"));
        var playerA = Player(asset, bindings);
        var playerB = Player(asset, bindings);
        var binderA = (ControlTrackBinder)playerA.Binders[0]!;
        var binderB = (ControlTrackBinder)playerB.Binders[0]!;
        playerA.Play();
        playerB.Play();
        playerA.Tick(0.5f);
        playerB.Tick(0.5f);
        var spawnA = binderA.SpawnedPrefabs[clip.Id];
        var spawnB = binderB.SpawnedPrefabs[clip.Id];

        playerB.Tick(1f); // crosses the clip's exit
        playerB.Stop();

        Assert.Equal(new[] { spawnB }, destroyed);
        Assert.Same(spawnA, binderA.SpawnedPrefabs[clip.Id]);
        Assert.Empty(binderB.SpawnedPrefabs);
    }

    [Fact]
    public void OverrideSnapshots_StayWithThePlayerThatCapturedThem()
    {
        TimelineRegistry.Reset();
        var id = BuiltinTrackTypeId.AnimationOverride.AsHandle();
        var speeds = new Dictionary<EntityRef, float> { [EntityA] = 1f, [EntityB] = 2f };
        TimelineRegistry.Register(id, () =>
            new AnimationOverrideBinder((entity, _) => speeds[entity], (entity, _, value) => speeds[entity] = value)
        );
        var curve = new Curve<float>(new[] { new CurveKey<float>(0f, 5f) }, CurveInterpolation.Linear);
        var clip = AnimationOverrideClip("Override", 0f, 1f, curve, "Speed");
        var track = Track("Override", id);
        track.AddClip(clip);
        var asset = Asset(2f, new[] { track });
        var playerA = Player(asset, RootBindings(EntityA));
        var playerB = Player(asset, RootBindings(EntityB));
        var binderA = (AnimationOverrideBinder)playerA.Binders[0]!;
        var binderB = (AnimationOverrideBinder)playerB.Binders[0]!;
        playerA.Play();
        playerB.Play();
        playerA.Tick(0.5f);
        playerB.Tick(0.5f);

        playerA.Tick(1f); // crosses the clip's exit

        Assert.Equal(1f, speeds[EntityA]);
        Assert.Equal(5f, speeds[EntityB]);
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

        var second = TimelineTestPlayers.Create();
        Assert.Throws<InvalidOperationException>(() => second.SetTimeline(asset, RootBindings()));
        Assert.Null(second.Timeline);
        Assert.Empty(second.Binders);
    }
}
