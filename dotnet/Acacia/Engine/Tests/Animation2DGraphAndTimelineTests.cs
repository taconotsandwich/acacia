#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Animation2D;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class Animation2DGraphAndTimelineTests
{
    [Fact]
    public void AnimationGraph2DAsset_And_Montage2DAsset_Expose_Typed_Handles()
    {
        var graph = new AnimationGraph2DAsset(AssetId.New());
        Assert.Equal("speed", graph.Float("speed").Name);
        Assert.Equal("grounded", graph.Bool("grounded").Name);
        Assert.Equal("combo", graph.Int("combo").Name);
        Assert.Equal("attack", graph.Trigger("attack").Name);
        Assert.Throws<ArgumentException>(() => graph.Float("   "));

        var montage = new Montage2DAsset(AssetId.New(), 42UL);
        Assert.Equal(42UL, montage.Handle);
    }

    [Fact]
    public void Timeline2DTracks_Load_Evaluate_Restore_And_Checkpoint()
    {
        Animation2DTimelineRegistration.Register();

        Assert.True(TimelineRegistry.TryResolveTrackType("Animator2DTrack", out var trackId));
        Assert.Equal(Animation2DTimelineRegistration.Animator2DTrackId, trackId);
        Assert.True(TimelineRegistry.TryResolveTrackType("Animator2DSkin", out var skinId));
        Assert.Equal(Animation2DTimelineRegistration.Animator2DSkinId, skinId);
        Assert.True(TimelineRegistry.TryResolveTrackType("Animator2DSlot", out var slotId));
        Assert.Equal(Animation2DTimelineRegistration.Animator2DSlotId, slotId);
        Assert.True(TimelineRegistry.TryResolveTrackType("AnimationOverride2D", out var overrideId));
        Assert.Equal(Animation2DTimelineRegistration.AnimationOverride2DId, overrideId);

        var clipGuid = Guid.NewGuid();
        var skinGuid = Guid.NewGuid();
        var doc = new Dictionary<string, object?>
        {
            ["schema"] = TimelineDefinition.SchemaId,
            ["duration"] = 2.0,
            ["bindings"] = new object[]
            {
                new Dictionary<string, object?>
                {
                    ["id"] = "hero",
                    ["kind"] = "Entity",
                    ["required"] = true,
                },
            },
            ["tracks"] = new object[]
            {
                new Dictionary<string, object?>
                {
                    ["id"] = "t1",
                    ["name"] = "Track",
                    ["type"] = "Animator2DTrack",
                    ["binding"] = "hero",
                    ["clips"] = new object[]
                    {
                        new Dictionary<string, object?>
                        {
                            ["id"] = "c1",
                            ["start"] = 0.0,
                            ["duration"] = 1.0,
                            ["clip"] = clipGuid.ToString(),
                            ["track"] = 1,
                            ["looped"] = true,
                            ["mix_blend"] = "Add",
                            ["speed"] = 1.5,
                            ["fade_in"] = 0.1,
                            ["fade_out"] = 0.2,
                        },
                    },
                },
                new Dictionary<string, object?>
                {
                    ["id"] = "t2",
                    ["name"] = "Skin",
                    ["type"] = "Animator2DSkin",
                    ["binding"] = "hero",
                    ["clips"] = new object[]
                    {
                        new Dictionary<string, object?>
                        {
                            ["id"] = "c2",
                            ["start"] = 0.0,
                            ["duration"] = 1.0,
                            ["skin"] = skinGuid.ToString(),
                        },
                    },
                },
                new Dictionary<string, object?>
                {
                    ["id"] = "t3",
                    ["name"] = "Slot",
                    ["type"] = "Animator2DSlot",
                    ["binding"] = "hero",
                    ["clips"] = new object[]
                    {
                        new Dictionary<string, object?>
                        {
                            ["id"] = "c3",
                            ["start"] = 0.0,
                            ["duration"] = 1.0,
                            ["slot"] = "weapon",
                            ["attachment"] = "sword",
                            ["tint"] = new object[] { 1.0, 0.5, 0.25, 1.0 },
                        },
                    },
                },
                new Dictionary<string, object?>
                {
                    ["id"] = "t4",
                    ["name"] = "Param",
                    ["type"] = "AnimationOverride2D",
                    ["binding"] = "hero",
                    ["parameter"] = "intensity",
                    ["clips"] = new object[]
                    {
                        new Dictionary<string, object?>
                        {
                            ["id"] = "c4",
                            ["start"] = 0.0,
                            ["duration"] = 1.0,
                            ["interpolation"] = "Linear",
                            ["keyframes"] = new object[]
                            {
                                new Dictionary<string, object?> { ["time"] = 0.0, ["value"] = 0.0 },
                                new Dictionary<string, object?> { ["time"] = 1.0, ["value"] = 1.0 },
                            },
                        },
                    },
                },
            },
        };

        var def = TimelineTomlLoader.Load(doc);
        Assert.Equal(4, def.Tracks.Count);

        var entity = new Entity(1UL);
        var bindings = new TimelineBindingSet();
        bindings.BindEntity(new TimelineBindingId("hero"), entity);
        var player = new TimelinePlayer();
        player.SetTimeline(def, bindings);

        // 1. Animator2DTrackBinder play/seek/stop + checkpoint.
        float lastSeek = -1f;
        bool stopped = false;
        var trackBinder = new Animator2DTrackBinder(
            (_, _) => new PlaybackHandle(7UL),
            (_, _, t) => lastSeek = t,
            (_, _, _, _) => stopped = true
        );
        var trackClip = Assert.IsType<TimelineAnimator2DTrackClip>(def.Tracks[0].Clips[0]);
        Assert.Equal(TrackMixBlend.Add, trackClip.MixBlend);
        trackBinder.OnClipEnter(entity, trackClip);
        trackBinder.Evaluate(entity, trackClip, 0.4f, 0.4f);
        Assert.Equal(0.6f, lastSeek, 3);
        var trackCtx = new TimelineEvaluationContext(player, def, bindings, def.Tracks[0], 0.4f);
        var trackCp = trackBinder.CaptureCheckpoint(trackCtx);
        trackBinder.OnClipExit(entity, trackClip);
        Assert.True(stopped);
        Assert.Empty(trackBinder.Active);
        trackCp.Restore(trackCtx);
        Assert.Single(trackBinder.Active);

        // 2. Animator2DSkinBinder enter/exit + checkpoint.
        AssetRef<Skin2DAsset>? activeSkin = null;
        var skinBinder = new Animator2DSkinBinder((_, s) => activeSkin = s);
        var skinClip = Assert.IsType<TimelineAnimator2DSkinClip>(def.Tracks[1].Clips[0]);
        skinBinder.OnClipEnter(entity, skinClip);
        Assert.Equal(skinGuid, activeSkin?.Id.Value);
        var skinCtx = new TimelineEvaluationContext(player, def, bindings, def.Tracks[1], 0.5f);
        var skinCp = skinBinder.CaptureCheckpoint(skinCtx);
        skinBinder.OnClipExit(entity, skinClip);
        Assert.Null(activeSkin);
        skinCp.Restore(skinCtx);
        Assert.Equal(skinGuid, activeSkin?.Id.Value);

        // 3. Animator2DSlotBinder enter/exit + checkpoint.
        string? appliedAttachment = null;
        Color? appliedTint = null;
        var slotBinder = new Animator2DSlotBinder(
            (_, _, att, tint) =>
            {
                appliedAttachment = att;
                appliedTint = tint;
            },
            (_, _, _) =>
            {
                appliedAttachment = null;
                appliedTint = null;
            }
        );
        var slotClip = Assert.IsType<TimelineAnimator2DSlotClip>(def.Tracks[2].Clips[0]);
        slotBinder.OnClipEnter(entity, slotClip);
        Assert.Equal("sword", appliedAttachment);
        Assert.Equal(0.5f, appliedTint?.G ?? -1f, 3);
        var slotCtx = new TimelineEvaluationContext(player, def, bindings, def.Tracks[2], 0.5f);
        var slotCp = slotBinder.CaptureCheckpoint(slotCtx);
        slotBinder.OnClipExit(entity, slotClip);
        Assert.Null(appliedAttachment);
        slotCp.Restore(slotCtx);
        Assert.Equal("sword", appliedAttachment);

        // 4. AnimationOverride2DBinder enter/evaluate/exit + checkpoint.
        float paramValue = 0.25f;
        var overrideBinder = new AnimationOverride2DBinder((_, _) => paramValue, (_, _, v) => paramValue = v);
        var overrideClip = Assert.IsType<TimelineAnimationOverride2DClip>(def.Tracks[3].Clips[0]);
        overrideBinder.OnClipEnter(entity, overrideClip);
        overrideBinder.Evaluate(entity, overrideClip, 0.5f, 0.5f);
        Assert.Equal(0.5f, paramValue, 3);
        var overrideCtx = new TimelineEvaluationContext(player, def, bindings, def.Tracks[3], 0.5f);
        var overrideCp = overrideBinder.CaptureCheckpoint(overrideCtx);
        overrideBinder.OnClipExit(entity, overrideClip);
        Assert.Equal(0.25f, paramValue, 3);
        overrideCp.Restore(overrideCtx);
        Assert.Equal(0.5f, paramValue, 3);
    }
}
