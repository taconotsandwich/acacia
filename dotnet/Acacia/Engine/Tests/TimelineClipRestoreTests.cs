using Acacia.Engine.Curves;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A clip that changes its target while entered gives the target back when it exits, however
/// the exit comes: activation and control clips restore the enabled state they found, a spawned
/// prefab is destroyed, and an animation override restores the parameter it overrode.
/// </summary>
/// <remarks>
/// Engine tests have no live world, so the binders get stand-ins for <c>Node.Enabled</c>,
/// <c>World.Spawn</c>, <c>Node.Destroy</c> and the animator parameter calls.
/// </remarks>
public sealed class TimelineClipRestoreTests : IDisposable
{
    private static readonly EntityRef Target = new(new Entity { Bits = 0x0000_0001_0000_0801 });
    private static readonly TimelineBindingId TargetId = new("Target");
    private static readonly TimelineBindingId PrefabId = new("Prefab");

    private readonly Dictionary<EntityRef, bool> _enabled = new();
    private readonly Dictionary<string, float> _parameters = new(StringComparer.Ordinal);
    private readonly List<Node> _spawned = new();
    private readonly List<string> _prefabLog = new();

    public TimelineClipRestoreTests()
    {
        TimelineRegistry.Reset();
        TimelineRegistry.Register(BuiltinTrackTypeId.Activation.AsHandle(), () =>
            new ActivationBinder(entity => _enabled[entity], (entity, enabled) => _enabled[entity] = enabled)
        );
        TimelineRegistry.Register(BuiltinTrackTypeId.Control.AsHandle(), () =>
            new ControlTrackBinder(
                entity => _enabled[entity],
                (entity, enabled) => _enabled[entity] = enabled,
                _ => Spawn(),
                node => _prefabLog.Add($"destroy {_spawned.IndexOf(node) + 1}")
            )
        );
        TimelineRegistry.Register(BuiltinTrackTypeId.AnimationOverride.AsHandle(), () =>
            new AnimationOverrideBinder(
                (_, parameter) => _parameters[parameter],
                (_, parameter, value) => _parameters[parameter] = value
            )
        );
    }

    public void Dispose() => TimelineRegistry.ResetForPlayExit();

    // -----------------------------------------------------------------
    // Activation
    // -----------------------------------------------------------------

    [Fact]
    public void EnabledTargetInAnEnabledWindow_StaysEnabledAfterIt()
    {
        _enabled[Target] = true;
        var player = Play(ActivationTrack(ActivationClip("A", 1f, 1f)));

        Assert.Equal(new[] { true, true }, EnabledAt(player, 1.5f, 2.5f));
    }

    [Fact]
    public void DisabledTargetInADisabledWindow_StaysDisabledAfterIt()
    {
        _enabled[Target] = false;
        var player = Play(ActivationTrack(DisabledWindow("A", 1f, 1f)));

        Assert.Equal(new[] { false, false }, EnabledAt(player, 1.5f, 2.5f));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Window_SetsItsStateWhileEntered_AndRestoresTheOriginalAfter(bool activeWhenInClip)
    {
        _enabled[Target] = !activeWhenInClip;
        var clip = ActivationClip("A", 1f, 1f);
        clip.ActiveWhenInClip = activeWhenInClip;
        var player = Play(ActivationTrack(clip));

        Assert.Equal(new[] { activeWhenInClip, !activeWhenInClip }, EnabledAt(player, 1.5f, 2.5f));
    }

    [Fact]
    public void OverlappingWindows_RestoreOnceAtTheLastExit()
    {
        _enabled[Target] = false;
        var player = Play(ActivationTrack(ActivationClip("A", 1f, 2f), ActivationClip("B", 2f, 2f)));

        Assert.Equal(new[] { true, true, true, false }, EnabledAt(player, 1.5f, 2.5f, 3.5f, 4.5f));
    }

    [Fact]
    public void DisabledWindowInsideAnEnabledWindow_HandsTheTargetBackToTheEnabledWindow()
    {
        _enabled[Target] = false;
        var player = Play(ActivationTrack(ActivationClip("A", 1f, 3f), DisabledWindow("B", 2f, 1f)));

        Assert.Equal(new[] { true, false, true, false }, EnabledAt(player, 1.5f, 2.5f, 3.5f, 4.5f));
    }

    // -----------------------------------------------------------------
    // Control
    // -----------------------------------------------------------------

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void OverlappingEnableEntityClips_RestoreTheTargetOnceAtTheLastExit(bool enabledBefore)
    {
        _enabled[Target] = enabledBefore;
        var player = Play(
            ControlTrack(
                new TimelineControlClip(new TimelineClipId("A"), 1f, 2f, TargetId, TimelineControlMode.EnableEntity),
                new TimelineControlClip(new TimelineClipId("B"), 2f, 2f, TargetId, TimelineControlMode.EnableEntity)
            )
        );

        Assert.Equal(new[] { true, true, true, enabledBefore }, EnabledAt(player, 1.5f, 2.5f, 3.5f, 4.5f));
    }

    [Fact]
    public void SpawnedPrefab_IsDestroyedWhenTheHeadSeeksOutAndWhenThePlayerStops()
    {
        var player = Play(
            ControlTrack(
                new TimelineControlClip(new TimelineClipId("A"), 1f, 2f, PrefabId, TimelineControlMode.SpawnPrefab)
            )
        );

        player.Tick(1.5f);
        player.Seek(0.5f);
        player.Tick(0f);
        player.Seek(2f);
        player.Tick(0f);
        player.Stop();

        Assert.Equal(new[] { "spawn 1", "destroy 1", "spawn 2", "destroy 2" }, _prefabLog);
    }

    // -----------------------------------------------------------------
    // Animation override
    // -----------------------------------------------------------------

    [Fact]
    public void OverriddenParameter_IsTheOriginalAfterSeekingOutOfAndBackIntoTheClip()
    {
        _parameters["Speed"] = 3f;
        var curve = new Curve<float>(new[] { new CurveKey<float>(0f, 5f) }, CurveInterpolation.Linear);
        var track = Track("Override", BuiltinTrackTypeId.AnimationOverride.AsHandle());
        track.AddClip(AnimationOverrideClip("A", 1f, 1f, curve, "Speed"));
        var player = Play(track);

        player.Tick(1.5f);
        Assert.Equal(5f, _parameters["Speed"]);
        player.Seek(0.5f);
        player.Tick(1f);
        player.Tick(1f);

        Assert.Equal(3f, _parameters["Speed"]);
    }

    // -----------------------------------------------------------------
    // Helpers
    // -----------------------------------------------------------------

    private List<bool> EnabledAt(TimelinePlayer player, params float[] times)
    {
        var states = new List<bool>();
        foreach (float time in times)
        {
            player.Tick(time - player.CurrentTime);
            states.Add(_enabled[Target]);
        }
        return states;
    }

    private Node Spawn()
    {
        var node = new Node(new Entity { Bits = 0x0000_0001_0000_0810UL + (ulong)_spawned.Count });
        _spawned.Add(node);
        _prefabLog.Add($"spawn {_spawned.Count}");
        return node;
    }

    private static TimelinePlayer Play(TimelineTrack track)
    {
        var asset = Asset(
            5f,
            new[] { track },
            bindings: new[]
            {
                RootBindingSlot,
                new TimelineBindingSlot(TargetId, TimelineBindingKind.Entity, Required: true),
                new TimelineBindingSlot(PrefabId, TimelineBindingKind.Asset, Required: true),
            }
        );
        var bindings = RootBindings(Target)
            .BindEntity(TargetId, Target)
            .BindAsset(PrefabId, AssetRef<NodeAsset>.Parse("6f9619ff-8b86-d011-b42d-00cf4fc964ff"));
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(asset, bindings);
        player.Play();
        return player;
    }

    private static TimelineTrack ActivationTrack(params TimelineActivationClip[] clips) =>
        TrackOf(BuiltinTrackTypeId.Activation, clips);

    private static TimelineTrack ControlTrack(params TimelineControlClip[] clips) =>
        TrackOf(BuiltinTrackTypeId.Control, clips);

    private static TimelineTrack TrackOf(BuiltinTrackTypeId typeId, IEnumerable<TimelineClip> clips)
    {
        var track = Track(typeId.ToString(), typeId.AsHandle());
        foreach (var clip in clips)
            track.AddClip(clip);
        return track;
    }

    private static TimelineActivationClip DisabledWindow(string id, float start, float duration)
    {
        var clip = ActivationClip(id, start, duration);
        clip.ActiveWhenInClip = false;
        return clip;
    }
}
