#nullable enable
using System.Reflection;
using System.Text;
using Acacia.Engine.Animation2D;
using Acacia.Engine.Animation3D;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Tests;

/// <summary>
/// A native app for one test on this thread, whose animators run the runtime's own systems. The
/// exports come from the runtime's <c>test-fixtures</c> build.
/// </summary>
internal sealed unsafe class AnimationNativeWorld : IDisposable
{
    internal static readonly string[] Exports =
    [
        "acacia_test_animation_world_install",
        "acacia_test_animation_world_uninstall",
        "acacia_test_animation_step",
        "acacia_test_animation_begin_script",
        "acacia_test_animation_end_script",
        "acacia_test_animation_load_sprite_clip",
        "acacia_test_animation_load_pose_clip",
        "acacia_test_animation_load_montage",
        "acacia_test_animation_load_graph",
        "acacia_test_animator3d_attach",
        "acacia_test_animation_catalog_unloadable",
    ];

    private readonly ulong _world;

    internal AnimationNativeWorld()
    {
        _world = NativeTestFixtures.acacia_test_animation_world_install();
        if (_world == 0)
            throw new InvalidOperationException("A native world is already pinned on this thread.");
    }

    internal EntityRef Spawn() => new(NativeMethods.acacia_entity_create());

    /// <summary>Load a one-shot forward clip of <paramref name="frames"/> frames.</summary>
    internal AssetRef<SpriteAnimationClipAsset> SpriteClip(uint frames, float secondsPerFrame)
    {
        byte* id = stackalloc byte[16];
        Require(
            NativeTestFixtures.acacia_test_animation_load_sprite_clip(frames, secondsPerFrame, (nint)id),
            "sprite clip"
        );
        return AssetRef<SpriteAnimationClipAsset>.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(id, 16)));
    }

    /// <summary>Load a pose clip that plays once, with <paramref name="tag"/> over its whole length.</summary>
    internal AssetRef<AnimationClipAsset> PoseClip(float seconds, string tag)
    {
        byte* id = stackalloc byte[16];
        byte[] name = Encoding.UTF8.GetBytes(tag);
        fixed (byte* namePtr = name)
        {
            Require(
                NativeTestFixtures.acacia_test_animation_load_pose_clip(seconds, (nint)namePtr, name.Length, (nint)id),
                "pose clip"
            );
        }

        return AssetRef<AnimationClipAsset>.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(id, 16)));
    }

    /// <summary>Load a one-section montage of <paramref name="clip"/>, for <paramref name="slot"/>.</summary>
    internal AssetRef<MontageAsset> Montage(AssetRef<AnimationClipAsset> clip, string slot, float seconds)
    {
        byte* clipId = stackalloc byte[16];
        UuidConvert.ToBigEndian(clip.Id.Value, new Span<byte>(clipId, 16));
        byte* id = stackalloc byte[16];
        byte[] name = Encoding.UTF8.GetBytes(slot);
        fixed (byte* namePtr = name)
        {
            Require(
                NativeTestFixtures.acacia_test_animation_load_montage(
                    (nint)clipId,
                    (nint)namePtr,
                    name.Length,
                    seconds,
                    (nint)id
                ),
                "montage"
            );
        }

        return AssetRef<MontageAsset>.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(id, 16)));
    }

    /// <summary>Load a graph through the same bytes and native loader an imported graph uses.</summary>
    internal AssetRef<AnimationGraphAsset> Graph(AnimationGraph graph)
    {
        byte[] bytes = new AnimationGraphAsset { Descriptor = graph.Build() }.ToRuntimeBytes();
        byte* id = stackalloc byte[16];
        fixed (byte* bytesPtr = bytes)
        {
            Require(
                NativeTestFixtures.acacia_test_animation_load_graph((nint)bytesPtr, bytes.Length, (nint)id),
                "graph"
            );
        }

        return AssetRef<AnimationGraphAsset>.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(id, 16)));
    }

    /// <summary>Catalog an asset whose references resolve and whose content will not load.</summary>
    internal AssetRef<T> Unloadable<T>()
        where T : Asset
    {
        byte[] name = Encoding.UTF8.GetBytes(typeof(T).GetCustomAttribute<AssetCatalogTypeAttribute>()!.Key);
        byte* id = stackalloc byte[16];
        fixed (byte* namePtr = name)
        {
            Require(
                NativeTestFixtures.acacia_test_animation_catalog_unloadable((nint)namePtr, name.Length, (nint)id),
                "unloadable asset"
            );
        }

        return AssetRef<T>.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(id, 16)));
    }

    /// <summary>Give <paramref name="entity"/> a pose animator, which meets its graph on the next frame.</summary>
    internal Animator3D AttachPoseAnimator(EntityRef entity, AssetRef<AnimationGraphAsset> graph)
    {
        byte* id = stackalloc byte[16];
        UuidConvert.ToBigEndian(graph.Id.Value, new Span<byte>(id, 16));
        Require(NativeTestFixtures.acacia_test_animator3d_attach(entity.Inner.Bits, (nint)id), "pose animator");
        return Animator3D.Of(entity);
    }

    /// <summary>Run one frame of the app's systems.</summary>
    internal void Step(float seconds)
    {
        if (NativeTestFixtures.acacia_test_animation_step(_world, seconds) == 0)
            throw new InvalidOperationException("The fixture app did not step.");
    }

    /// <summary>
    /// Run one frame as a host does: <paramref name="script"/> under deferred commands, which apply
    /// before the frame's animation runs.
    /// </summary>
    internal void Frame(float seconds, Action script)
    {
        NativeTestFixtures.acacia_test_animation_begin_script();
        try
        {
            script();
        }
        finally
        {
            NativeTestFixtures.acacia_test_animation_end_script();
        }

        Step(seconds);
    }

    public void Dispose() => _ = NativeTestFixtures.acacia_test_animation_world_uninstall(_world);

    private static void Require(byte loaded, string what)
    {
        if (loaded == 0)
            throw new InvalidOperationException(NativeErrors.Describe($"The fixture {what} did not load."));
    }
}
