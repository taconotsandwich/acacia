using Acacia.Engine.Rendering2D;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Animation2D;

/// <summary>Event emitted on the frame a finite clip finishes on an <see cref="Animator2D"/>.</summary>
public readonly record struct Animator2DFinishedEvent(Node? Entity, AssetId Clip);

/// <summary>
/// Controls frame-based 2D sprite animation playback on an entity.
/// </summary>
/// <remarks>
/// The native tick system advances playback every frame and the 2D render
/// feature overrides the entity's <see cref="SpriteRenderer"/> sprite at draw
/// time, so binding a clip with <see cref="Play(AssetRef{SpriteAnimationClipAsset})"/> is all a script needs to do
/// to start animation. The authored renderer sprite is not mutated.
/// </remarks>
public sealed partial class Animator2D : Component2D
{
    internal Animator2D(EntityRef entity) { Entity = entity; Transform2D = Transform2D.For(entity.Inner); }

    /// <summary>Return the entity's native Animator2D wrapper, throwing if absent.</summary>
    public static Animator2D Of(EntityRef entity) =>
        ComponentRegistry.TryGet<Animator2D>(entity.Inner, out var animator)
            ? animator!
            : throw new InvalidOperationException("Entity does not have an Animator2D component.");

    /// <summary>
    /// Bind a <see cref="SpriteAnimationClipAsset"/> and start playback from the
    /// first frame.
    /// </summary>
    /// <remarks>
    /// The clip is resolved through the world's AssetServer so the new handle
    /// participates in the catalog reference graph. Callers do not need to
    /// pre-load the clip to keep it alive; the animator holds the reference
    /// once set.
    /// </remarks>
    public unsafe void Play(AssetRef<SpriteAnimationClipAsset> clip)
    {
        if (clip.IsEmpty)
            throw new ArgumentException("Animation clip reference must not be empty.", nameof(clip));
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(clip.Id.Value, new Span<byte>(idBytes, 16));
        StatusCode status = NativeMethods.acacia_animator2d_play(
            Entity.Inner, (IntPtr)idBytes);
        ThrowIfFailed(status);
    }

    /// <summary>Pause playback. The playhead position is preserved.</summary>
    public void Pause() =>
        ThrowIfFailed(NativeMethods.acacia_animator2d_pause(Entity.Inner));

    /// <summary>Resume playback from the current playhead position.</summary>
    public void Resume() =>
        ThrowIfFailed(NativeMethods.acacia_animator2d_resume(Entity.Inner));

    /// <summary>
    /// Playback speed multiplier. <c>1.0</c> = forward normal, values below
    /// zero play in reverse, and <c>0.0</c> freezes on the current frame.
    /// </summary>
    public float Speed
    {
        set
        {
            if (!float.IsFinite(value))
                throw new ArgumentOutOfRangeException(nameof(value), value, "Speed must be finite.");
            ThrowIfFailed(NativeMethods.acacia_animator2d_set_speed(
                Entity.Inner, value));
        }
    }

    /// <summary>Clock domain name driving this animator (<c>"game"</c> by default).</summary>
    public unsafe string Clock
    {
        get => ClockNameCodec.ReadClockName(
            (ptr, cap, len) => NativeMethods.acacia_animator2d_get_clock(Entity.Inner, ptr, cap, len),
            ThrowIfFailed);
        set => ClockNameCodec.WriteClockName(
            value,
            allowEmpty: false,
            (ptr, len) => NativeMethods.acacia_animator2d_set_clock(Entity.Inner, ptr, len),
            ThrowIfFailed);
    }

    /// <summary>
    /// <c>true</c> only on the frame a <c>Once</c> clip finished.
    /// </summary>
    public unsafe bool JustFinished
    {
        get
        {
            byte finished = 0;
            StatusCode status = NativeMethods.acacia_animator2d_just_finished(
                Entity.Inner, (IntPtr)(&finished));
            ThrowIfFailed(status);
            return ReadBoolByte(finished, nameof(JustFinished));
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
            StatusCode status = NativeMethods.acacia_animator2d_current_frame(
                Entity.Inner, (IntPtr)(&frame));
            ThrowIfFailed(status);
            if (frame < -1)
                throw new InvalidOperationException($"Animator2D current frame returned invalid index {frame}.");
            return frame;
        }
    }

    private static bool ReadBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new InvalidOperationException($"{name} returned invalid boolean byte {value}.");
        return value != 0;
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Native Animator2D call failed", status));
    }
}
