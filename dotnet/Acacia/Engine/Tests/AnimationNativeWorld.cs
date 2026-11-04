#nullable enable
using Acacia.Engine.Animation2D;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Tests;

/// <summary>
/// A native world for one test on this thread, whose animators run the runtime's own
/// code. The exports come from the runtime's <c>test-fixtures</c> build.
/// </summary>
internal sealed unsafe class AnimationNativeWorld : IDisposable
{
    internal static readonly string[] SpriteExports =
    [
        "acacia_test_animation_world_install",
        "acacia_test_animation_world_uninstall",
        "acacia_test_animation_load_sprite_clip",
        "acacia_test_animator2d_tick",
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
    internal AssetRef<SpriteAnimationClip> SpriteClip(uint frames, float secondsPerFrame)
    {
        byte* id = stackalloc byte[16];
        if (NativeTestFixtures.acacia_test_animation_load_sprite_clip(frames, secondsPerFrame, (nint)id) == 0)
            throw new InvalidOperationException("The fixture clip did not load.");
        return AssetRef<SpriteAnimationClip>.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(id, 16)));
    }

    /// <summary>Advance an entity's sprite animator as its tick system would.</summary>
    internal void TickSprite(EntityRef entity, float seconds)
    {
        if (NativeTestFixtures.acacia_test_animator2d_tick(entity.Inner.Bits, seconds) == 0)
            throw new InvalidOperationException("The entity has no sprite animator to tick.");
    }

    public void Dispose() => _ = NativeTestFixtures.acacia_test_animation_world_uninstall(_world);
}
