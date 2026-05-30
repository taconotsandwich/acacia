namespace Acacia.Engine;

/// <summary>
/// Plays a frame-based sprite-sheet animation on an entity. Wraps the native
/// <c>AnimatedSpritePlayer</c> backed by <c>acacia_sprite::AnimatedSpritePlayer</c>.
/// </summary>
/// <remarks>
/// <para>
/// The native tick system advances playback every frame and the 2D render
/// feature overrides the entity's <see cref="SpriteRenderer"/> sprite at draw
/// time, so binding a clip with <see cref="Play"/> is all a script needs to do
/// to start a looping animation -- no per-frame sprite swaps required.
/// </para>
/// <para>
/// Unlike most component wrappers, <see cref="Play"/> inserts the underlying
/// <c>AnimatedSpritePlayer</c> when the entity does not already carry one, so a
/// script can drive any live entity that also has a <see cref="SpriteRenderer"/>.
/// The other members require the player to exist and throw otherwise. The
/// component is not yet exposed through <see cref="Component.Get{T}"/> /
/// <see cref="Component.Require{T}"/>; use <see cref="Of"/> when you know a node
/// carries (or should carry) a player. Parallel to <see cref="Camera2D.Of"/>.
/// </para>
/// </remarks>
public sealed class AnimatedSpritePlayer : Component
{
    internal AnimatedSpritePlayer(EntityRef entity) { Entity = entity; Transform = new Transform(entity.Inner); }

    /// <summary>Wrap an entity's native AnimatedSpritePlayer for FFI access.</summary>
    public static AnimatedSpritePlayer Of(EntityRef entity) => new(entity);

    /// <summary>
    /// Bind a <see cref="SpriteAnimation"/> clip and start playback from the
    /// first frame. Inserts an <c>AnimatedSpritePlayer</c> on the entity when
    /// absent.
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
                NativeErrors.Describe("Native AnimatedSpritePlayer call failed", status));
    }
}
