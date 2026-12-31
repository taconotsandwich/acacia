#nullable enable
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
        "acacia_test_animation_load_sprite_clip",
        "acacia_test_animation_load_pose_clip",
        "acacia_test_animation_load_graph",
        "acacia_test_animator3d_attach",
        "acacia_test_animator2d_attach",
    ];

    private readonly ulong _world;

    internal AnimationNativeWorld()
    {
        _world = NativeTestFixtures.acacia_test_animation_world_install();
        if (_world == 0)
            throw new InvalidOperationException("A native world is already pinned on this thread.");
    }

    internal Entity Spawn() => NativeMethods.acacia_entity_create();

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
    internal AssetRef<AnimationClip3DAsset> PoseClip(float seconds, string tag)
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

        return AssetRef<AnimationClip3DAsset>.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(id, 16)));
    }

    /// <summary>Load a graph through the same bytes and native loader an imported graph uses.</summary>
    internal AssetRef<AnimationGraph3DAsset> Graph(AnimationGraph3D graph)
    {
        byte[] bytes = AnimationGraphBinary.Write(graph.Build());
        byte* id = stackalloc byte[16];
        fixed (byte* bytesPtr = bytes)
        {
            Require(
                NativeTestFixtures.acacia_test_animation_load_graph((nint)bytesPtr, bytes.Length, (nint)id),
                "graph"
            );
        }

        return AssetRef<AnimationGraph3DAsset>.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(id, 16)));
    }

    /// <summary>Give <paramref name="entity"/> a pose animator, which meets its graph on the next frame.</summary>
    internal Animator3D AttachPoseAnimator(Entity entity, AssetRef<AnimationGraph3DAsset> graph)
    {
        byte* id = stackalloc byte[16];
        UuidConvert.ToBigEndian(graph.Id.Value, new Span<byte>(id, 16));
        Require(NativeTestFixtures.acacia_test_animator3d_attach(entity.Bits, (nint)id), "pose animator");
        return Animator3D.Of(entity);
    }

    /// <summary>
    /// Give <paramref name="entity"/> a 2D animator, which on the next frame meets a graph with the float
    /// <c>speed</c>, the bool <c>grounded</c>, the int <c>combo</c> and the trigger <c>fire</c>.
    /// </summary>
    internal Animator2D AttachAnimator2D(Entity entity)
    {
        Require(NativeTestFixtures.acacia_test_animator2d_attach(entity.Bits), "2D animator");
        return Animator2D.Of(entity);
    }

    /// <summary>Run one frame of the app's systems.</summary>
    internal void Step(float seconds)
    {
        if (NativeTestFixtures.acacia_test_animation_step(_world, seconds) == 0)
            throw new InvalidOperationException("The fixture app did not step.");
    }

    public void Dispose() => _ = NativeTestFixtures.acacia_test_animation_world_uninstall(_world);

    private static void Require(byte loaded, string what)
    {
        if (loaded == 0)
            throw new InvalidOperationException(NativeErrors.Describe($"The fixture {what} did not load."));
    }
}
