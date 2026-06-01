namespace Acacia.Engine;

/// <summary>
/// Plays a frame-based sprite-sheet animation on an entity. Wraps the native
/// <c>AnimatedSpritePlayer2D</c> backed by <c>acacia_sprite::AnimatedSpritePlayer2D</c>.
/// </summary>
/// <remarks>
/// <para>
/// The native tick system advances playback every frame and the 2D render
/// feature overrides the entity's <see cref="SpriteRenderer2D"/> sprite at draw
/// time, so binding a clip with <see cref="Play"/> is all a script needs to do
/// to start a looping animation -- no per-frame sprite swaps required.
/// </para>
/// <para>
/// The component is exposed through <see cref="Component.Get{T}"/> /
/// <see cref="Component.Require{T}"/> when the node carries a player.
/// </para>
/// </remarks>
public sealed class AnimatedSpritePlayer2D : Component2D
{
    internal AnimatedSpritePlayer2D(EntityRef entity) { Entity = entity; Transform2D = Transform2D.For(entity.Inner); }

    /// <summary>Return the entity's native AnimatedSpritePlayer2D wrapper, throwing if absent.</summary>
    public static AnimatedSpritePlayer2D Of(EntityRef entity) =>
        ComponentRegistry.TryGet<AnimatedSpritePlayer2D>(entity.Inner, out var player)
            ? player!
            : throw new InvalidOperationException("Entity does not have an AnimatedSpritePlayer2D component.");

    /// <summary>
    /// Bind a <see cref="SpriteAnimation"/> clip and start playback from the
    /// first frame.
    /// </summary>
    /// <remarks>
    /// The clip is resolved through the world's AssetServer so the new handle
    /// participates in the catalog reference graph -- callers do not need to
    /// pre-load the clip to keep it alive, the player holds the reference once
    /// set.
    /// </remarks>
    public unsafe void Play(AssetRef<SpriteAnimation> animation)
    {
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(animation.Id.Value, idBytes);
        StatusCode status = NativeMethods.acacia_animated_sprite_player_play(
            Entity.Inner, (IntPtr)idBytes);
        ThrowIfFailed(status);
    }

    /// <summary>Pause playback. The playhead position is preserved.</summary>
    public void Pause() =>
        ThrowIfFailed(NativeMethods.acacia_animated_sprite_player_pause(Entity.Inner));

    /// <summary>Resume playback from the current playhead position.</summary>
    public void Resume() =>
        ThrowIfFailed(NativeMethods.acacia_animated_sprite_player_resume(Entity.Inner));

    /// <summary>
    /// Playback speed multiplier. <c>1.0</c> = forward normal, values below
    /// zero play in reverse, and <c>0.0</c> freezes on the current frame.
    /// </summary>
    public float Speed
    {
        set => ThrowIfFailed(NativeMethods.acacia_animated_sprite_player_set_speed(
            Entity.Inner, value));
    }

    /// <summary>
    /// <c>true</c> only on the frame a <c>Once</c> clip finished. Useful for
    /// "play once, then react on the final frame" gameplay logic.
    /// </summary>
    public unsafe bool JustFinished
    {
        get
        {
            byte finished = 0;
            StatusCode status = NativeMethods.acacia_animated_sprite_player_just_finished(
                Entity.Inner, (IntPtr)(&finished));
            ThrowIfFailed(status);
            return finished != 0;
        }
    }

    /// <summary>
    /// Index of the currently-resolved frame, or <c>-1</c> when the bound clip
    /// has not finished loading.
    /// </summary>
    public unsafe int CurrentFrame
    {
        get
        {
            int frame = -1;
            StatusCode status = NativeMethods.acacia_animated_sprite_player_current_frame(
                Entity.Inner, (IntPtr)(&frame));
            ThrowIfFailed(status);
            return frame;
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Native AnimatedSpritePlayer2D call failed", status));
    }
}
