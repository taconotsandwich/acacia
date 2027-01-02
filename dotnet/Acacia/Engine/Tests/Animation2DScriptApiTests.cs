using System.Numerics;
using System.Runtime.CompilerServices;
using Acacia.Editor.Testing;
using Acacia.Engine.Animation;
using Acacia.Engine.Animation2D;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class Animation2DScriptApiTests
{
    private static readonly AssetRef<AnimationClip2DAsset> ClipA = AssetRef<AnimationClip2DAsset>.From(
        AssetId.FromStableName("clip2d:idle")
    );

    private static readonly AssetRef<AnimationClip2DAsset> ClipB = AssetRef<AnimationClip2DAsset>.From(
        AssetId.FromStableName("clip2d:walk")
    );

    private static readonly AssetRef<Skeleton2DAsset> SkeletonRef = AssetRef<Skeleton2DAsset>.From(
        AssetId.FromStableName("skeleton2d:hero")
    );

    private static Animator2D DummyAnimator => new(new Entity(0x0000000100000001UL));

    [Fact]
    public void EnumAndValueContractsMatchNativeLayout()
    {
        Assert.Equal(
            new byte[] { 0, 1, 2, 3 },
            new[] { TrackMixBlend.Replace, TrackMixBlend.Setup, TrackMixBlend.First, TrackMixBlend.Add }.Select(v =>
                (byte)v
            )
        );
        Assert.Equal(new byte[] { 0, 1 }, new[] { RagdollMode2D.Animated, RagdollMode2D.Ragdoll }.Select(v => (byte)v));

        BonePose2D identity = BonePose2D.Identity;
        Assert.Equal(NodePose2D.Identity, identity.Trs);
        Assert.Equal(Vector2.Zero, identity.Shear);

        foreach (var options in new[] { default, new TrackPlayOptions(), new TrackPlayOptions(looped: false) })
        {
            Assert.False(options.Looped);
            Assert.Null(options.Fade);
            Assert.Equal(TrackMixBlend.Replace, options.MixBlend);
            Assert.Equal(1f, options.Alpha);
            Assert.Equal(1f, options.Speed);
            Assert.False(options.HoldPrevious);
            Assert.True(options.ShortestRotation);
        }
        var set = new TrackPlayOptions
        {
            Alpha = 0f,
            Speed = 0f,
            ShortestRotation = false,
            Fade = default(AnimationFade),
        };
        Assert.Equal(0f, set.Alpha);
        Assert.Equal(0f, set.Speed);
        Assert.False(set.ShortestRotation);
        Assert.Equal(0f, set.Fade!.Value.Seconds);
        foreach (var options in new[] { default, new SpritePlayOptions(), new SpritePlayOptions(1f) })
        {
            Assert.Equal(1f, options.Speed);
            Assert.Equal(SpriteReplacement.Interrupt, options.Replacement);
        }

        var playback = default(AnimationPlayback2D);
        Assert.Equal(PlaybackStatus.Unknown, playback.Status);
        Assert.Equal(PlaybackResult.Unknown, playback.Result);
        Assert.Equal(PlaybackContribution.None, playback.Contribution);
        playback.Stop();
        playback.Release();
        Assert.Equal(default, playback.Then(ClipB));
        Assert.Equal(default, playback.ThenEmpty(AnimationFade.Fade(0.1f)));
        Assert.Equal(PlaybackStatus.Unknown, DummyAnimator.QueryPlayback(default));
    }

    [Fact]
    public void ManagedGuardsRejectInvalidArgumentsBeforeNative()
    {
        Animator2D animator = DummyAnimator;

        Assert.Throws<ArgumentException>(() => animator.SetSkeleton(AssetRef<Skeleton2DAsset>.Empty));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Speed = -0.1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Speed = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.UpdateMode = (AnimationUpdateMode)9);
        Assert.Throws<ArgumentException>(() => animator.PlayTrack(0, AssetRef<AnimationClip2DAsset>.Empty));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.PlayTrack(-1, ClipA));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.PlayTrack(0, ClipA, speed: -1f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            animator.PlayTrack(0, ClipA, new TrackPlayOptions { Alpha = 1.5f })
        );
        Assert.Throws<ArgumentException>(() => animator.SetMix(AssetRef<AnimationClip2DAsset>.Empty, ClipB, default));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.SetTrackAlpha(0, -0.1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.SetTrackSpeed(0, float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.SeekTrack(0, float.PositiveInfinity));
        Assert.Throws<ArgumentException>(() => animator.StopPlayback(default));
        Assert.Throws<ArgumentException>(() => animator.ReleasePlayback(default));
        Assert.Throws<ArgumentException>(() => animator.ReleaseOwner(PlaybackOwner.None));
        Assert.Throws<ArgumentException>(() => animator.IsTagActive(new AnimationTag("")));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            animator.SetIKMix(new IKConstraintIndex(0), 0.5f, softness: 0f, bendDirection: 0)
        );
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.EnterRagdoll(-0.1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.RecoverFromRagdoll(float.NaN));
#endif
    }

    [Fact]
    public void AllSevenSkeletalComponentsAndRuntimeSkinRoundTripThroughNative()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "animation2d.script_api",
                "acacia_script_harness_install",
                "acacia_script_harness_uninstall",
                "acacia_script_harness_add_component",
                "acacia_node_create_with_dimension",
                "acacia_component_exists",
                "acacia_component_get_enabled",
                "acacia_component_set_enabled",
                "acacia_runtime_skin2d_create",
                "acacia_runtime_skin2d_clear",
                "acacia_runtime_skin2d_release",
                "acacia_runtime_skin2d_finalize",
                "acacia_animator2d_set_skeleton",
                "acacia_animator2d_set_runtime_skin",
                "acacia_animator2d_clear_skin",
                "acacia_animator2d_get_speed",
                "acacia_animator2d_set_speed",
                "acacia_animator2d_get_flip_x",
                "acacia_animator2d_set_flip_x",
                "acacia_animator2d_play_track",
                "acacia_animator2d_then_track",
                "acacia_animator2d_then_empty_track",
                "acacia_animator2d_get_track_playback",
                "acacia_animator2d_get_track_alpha",
                "acacia_animator2d_set_track_alpha",
                "acacia_animator2d_query_playback",
                "acacia_animator2d_stop_playback",
                "acacia_skeleton_renderer_get_color",
                "acacia_skeleton_renderer_set_color",
                "acacia_skeleton_renderer_get_dark_color",
                "acacia_skeleton_renderer_set_dark_color",
                "acacia_skeleton_renderer_get_separator_slots",
                "acacia_skeleton_renderer_set_separator_slots",
                "acacia_skeleton_shadow_caster_get_source_slot",
                "acacia_skeleton_shadow_caster_set_source_slot",
                "acacia_socket_attachment2d_get_bone_name",
                "acacia_socket_attachment2d_set_bone_name",
                "acacia_transform_animation_target2d_get_bone_index",
                "acacia_transform_animation_target2d_set_bone_index",
                "acacia_skeleton_collider_get_is_trigger",
                "acacia_skeleton_collider_set_is_trigger",
                "acacia_ragdoll_mapping2d_get_mode",
                "acacia_ragdoll_mapping2d_set_mode",
                "acacia_ragdoll_mapping2d_push_bone",
                "acacia_ragdoll_mapping2d_bone_count",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        RuntimeSkin2D staleSkin;
        using (var firstWorld = new ScriptHarness())
        {
            staleSkin = new RuntimeSkin2D(SkeletonRef);
        }

        using var harness = new ScriptHarness();

        // Cross-world isolation: staleSkin from dropped firstWorld fails with WorldDropped and never aliases harness.
        using var liveWorldSkin = new RuntimeSkin2D(SkeletonRef);
        Assert.Throws<RuntimeSkin2DException>(() => staleSkin.Clear());
        liveWorldSkin.Clear();
        staleSkin.Dispose();

        Node node = World.CreateNode(NodeDimension.D2);
        Node body = World.CreateNode(NodeDimension.D2);

        // Animator2D properties, enablement, RuntimeSkin2D, and multi-track playback chaining.
        Animator2D animator = harness.AddComponent<Animator2D>(node);
        Assert.Same(animator, node.Require<Animator2D>());
        Assert.True(animator.Enabled);
        animator.Speed = 1.75f;
        animator.AutoPlay = false;
        animator.UpdateMode = AnimationUpdateMode.Fixed;
        animator.Clock = ClockId.Real;
        animator.FlipX = true;
        animator.FlipY = true;
        Assert.Equal(1.75f, animator.Speed);
        Assert.False(animator.AutoPlay);
        Assert.Equal(AnimationUpdateMode.Fixed, animator.UpdateMode);
        Assert.Equal(ClockId.Real, animator.Clock);
        Assert.True(animator.FlipX);
        Assert.True(animator.FlipY);

        animator.SetSkeleton(SkeletonRef);
        BindUnretainedRuntimeSkin(animator);
        GC.Collect();
        GC.WaitForPendingFinalizers();
        GC.Collect();
        using (var runtimeSkin = new RuntimeSkin2D(SkeletonRef))
        {
            runtimeSkin.Clear();
            animator.SetRuntimeSkin(runtimeSkin);
        }
        animator.ClearSkin();

        Assert.Throws<Animator2DException>(() => animator.SetTrackAlpha(0, 0.5f));

        AnimationPlayback2D p1 = animator.PlayTrack(0, ClipA, looped: false, TrackMixBlend.Replace, speed: 1.25f);
        Assert.True(p1.Handle.IsValid);
        Assert.Equal(p1.Handle, animator.GetTrackPlayback(0));
        Assert.Equal(PlaybackResult.Active, p1.Result);

        animator.SetTrackAlpha(0, 0.6f);
        Assert.True(animator.TryGetTrackAlpha(0, out float alpha));
        Assert.Equal(0.6f, alpha);

        AnimationPlayback2D pDefault = p1.Then(ClipB);
        Assert.True(pDefault.Handle.IsValid);
        AnimationPlayback2D p2 = p1.Then(ClipB, new TrackPlayOptions { Looped = true, Speed = 2f });
        Assert.True(p2.Handle.IsValid);
        AnimationPlayback2D p3 = p1.ThenEmpty(AnimationFade.Fade(0.15f), delay: 0.1f);
        Assert.True(p3.Handle.IsValid);

        p1.Stop(PlaybackStop.Immediate);
        Assert.Equal(PlaybackResult.Cancelled, p1.Result);

        // SkeletonRenderer (: Renderer2D) properties, two-color dark tint, slot tints, and separators.
        SkeletonRenderer renderer = harness.AddComponent<SkeletonRenderer>(node);
        Assert.True(renderer.Enabled);
        renderer.Color = new Color(0.5f, 0.6f, 0.7f, 1f);
        renderer.DarkColor = new Color(0.1f, 0.2f, 0.3f, 1f);
        renderer.Fill = new Color(1f, 1f, 1f, 0.25f);
        renderer.SortLayer = new SortLayer(2);
        renderer.SortOrder = new SortOrder(-9);
        renderer.PremultipliedAlpha = false;
        renderer.SetSlotTintOverride(0, new SlotTintOverride2D(Color.White, Color.Black));
        SlotTintOverride2D? slotTint = renderer.SlotTintOverride(0);
        Assert.NotNull(slotTint);
        Assert.Equal(Color.Black, slotTint.Value.DarkColor);
        Assert.True(renderer.ClearSlotTintOverride(0));
        renderer.SeparatorSlots = [4, 1, 4];
        Assert.Equal(new ushort[] { 1, 4 }, renderer.SeparatorSlots);

        // SkeletonShadowCaster, SocketAttachment2D, TransformAnimationTarget2D, SkeletonCollider, RagdollMapping2D.
        SkeletonShadowCaster shadow = harness.AddComponent<SkeletonShadowCaster>(node);
        shadow.SourceSlot = "hull";
        Assert.Equal("hull", shadow.SourceSlot);

        SocketAttachment2D socket = harness.AddComponent<SocketAttachment2D>(node);
        socket.Source = node.Inner;
        socket.BoneName = "hand_r";
        socket.OffsetPosition = new Vector2(3f, -2f);
        socket.OffsetRotation = 0.5f;
        socket.OffsetScale = new Vector2(1.5f, 1.5f);
        Assert.Equal("hand_r", socket.BoneName);
        Assert.Equal(new Vector2(3f, -2f), socket.OffsetPosition);

        TransformAnimationTarget2D target = harness.AddComponent<TransformAnimationTarget2D>(node);
        target.BoneIndex = 2;
        target.ImportScale = 0.5f;
        Assert.Equal((ushort)2, target.BoneIndex);
        Assert.Equal(0.5f, target.ImportScale);

        SkeletonCollider collider = harness.AddComponent<SkeletonCollider>(node);
        collider.SlotName = "hitbox";
        collider.AttachmentOverride = "sword_box";
        collider.IsTrigger = true;
        Assert.True(collider.IsTrigger);
        Assert.Equal("hitbox", collider.SlotName);

        RagdollMapping2D ragdoll = harness.AddComponent<RagdollMapping2D>(node);
        ragdoll.Mode = RagdollMode2D.Ragdoll;
        ragdoll.BlendDuration = 0.25f;
        ragdoll.RecoveryRootBone = "pelvis";
        ragdoll.Bones = [new RagdollBoneEntry2D("pelvis", body.Inner, 0.8f)];
        Assert.Equal(RagdollMode2D.Ragdoll, ragdoll.Mode);
        IReadOnlyList<RagdollBoneEntry2D> bones = ragdoll.Bones;
        Assert.Single(bones);
        Assert.Equal("pelvis", bones[0].BoneName);
        Assert.Equal(body.Inner, bones[0].BodyEntity);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static void BindUnretainedRuntimeSkin(Animator2D animator)
    {
        var transient = new RuntimeSkin2D(SkeletonRef);
        animator.SetRuntimeSkin(transient);
    }

    [Fact]
    public void UnsetRowsReadAsTheirDefaults()
    {
        Assert.Equal(Mathematics.Color.White, default(SlotTintOverride2D).Color);
        Assert.Equal(string.Empty, default(RagdollBoneEntry2D).BoneName);
        Assert.Equal(1f, default(RagdollBoneEntry2D).PhysicsWeight);
    }
}
