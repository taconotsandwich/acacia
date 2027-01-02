#nullable enable
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

public sealed partial class Animator2D
{
    /// <summary>Ask a 2D graph state's playback channel to show it on its next evaluation.</summary>
    public AnimationPlayback2D PlayState(
        AnimationState state,
        AnimationFade fade = default,
        AnimationRestart restart = AnimationRestart.Restart,
        AnimationSync sync = AnimationSync.None,
        PlaybackOwner owner = default
    )
    {
        RequireState(state, nameof(state));
        RequireFade(fade, nameof(fade));
        EnumGuards.ThrowIfUndefined(restart, nameof(restart));
        EnumGuards.ThrowIfUndefined(sync, nameof(sync));
        unsafe
        {
            FfiPlaybackHandle result;
            Animator2DException.ThrowIfFailed(
                NativeMethods.acacia_animator2d_play_state(
                    Entity,
                    state.Channel.Value,
                    state.Index,
                    fade.Seconds,
                    fade.Curve.Wire,
                    (byte)restart,
                    (byte)sync,
                    owner.Value,
                    (nint)(&result)
                ),
                "Animator2D state play failed"
            );
            return NewPlayback(result);
        }
    }

    internal AnimationPlayback2D Then(
        PlaybackHandle predecessor,
        AnimationState state,
        AnimationFade fade,
        float earlyFade,
        AnimationSync sync
    )
    {
        RequireHandle(predecessor, nameof(predecessor));
        RequireState(state, nameof(state));
        RequireFade(fade, nameof(fade));
        AnimationGuards.RequireFinite(earlyFade, nameof(earlyFade));
        AnimationGuards.RequireNonNegative(earlyFade, nameof(earlyFade));
        EnumGuards.ThrowIfUndefined(sync, nameof(sync));
        unsafe
        {
            FfiPlaybackHandle result;
            Animator2DException.ThrowIfFailed(
                NativeMethods.acacia_animator2d_then_state(
                    Entity,
                    Ffi(predecessor),
                    state.Channel.Value,
                    state.Index,
                    fade.Seconds,
                    fade.Curve.Wire,
                    earlyFade,
                    (byte)sync,
                    (nint)(&result)
                ),
                "Animator2D state follow-on failed"
            );
            return NewPlayback(result);
        }
    }

    /// <summary>Seek the shown state's clips to <paramref name="normalizedTime"/>.</summary>
    public void SeekState(
        AnimationState state,
        float normalizedTime,
        AnimationSeekEvents events = AnimationSeekEvents.Silent
    )
    {
        RequireState(state, nameof(state));
        AnimationGuards.RequireFinite(normalizedTime, nameof(normalizedTime));
        EnumGuards.ThrowIfUndefined(events, nameof(events));
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_seek_state(
                Entity,
                state.Channel.Value,
                state.Index,
                normalizedTime,
                (byte)events
            ),
            "Animator2D state seek failed"
        );
    }

    /// <summary>Play a loaded <see cref="Montage2DAsset"/> with explicit replacement policy.</summary>
    public AnimationPlayback2D PlayMontage(
        AssetHandle<Montage2DAsset> montage,
        SlotReplacement replacement,
        float speed = 1f,
        PlaybackOwner owner = default,
        PlaybackStop onOwnerExit = PlaybackStop.BlendOut
    )
    {
        ArgumentNullException.ThrowIfNull(montage);
        EnumGuards.ThrowIfUndefined(replacement, nameof(replacement));
        EnumGuards.ThrowIfUndefined(onOwnerExit, nameof(onOwnerExit));
        AnimationGuards.RequireFinite(speed, nameof(speed));
        var handle = montage.Handle;
        if (handle == 0)
            throw new AnimationPlayException(
                AnimationPlayError.MontageNotLoaded,
                $"Montage2D asset '{montage.AssetRef}' is not loaded."
            );

        unsafe
        {
            FfiPlaybackHandle result;
            var status = NativeMethods.acacia_animator2d_play_montage(
                Entity,
                handle,
                speed,
                owner.Value,
                (byte)replacement,
                (byte)onOwnerExit,
                (nint)(&result)
            );
            GC.KeepAlive(montage);
            Animator2DException.ThrowIfFailed(status, "Animator2D montage play failed");
            return NewPlayback(result);
        }
    }

    /// <summary>Play a loaded <see cref="Montage2DAsset"/> under its authored interruption policy.</summary>
    public AnimationPlayback2D PlayMontage(
        AssetHandle<Montage2DAsset> montage,
        float speed = 1f,
        PlaybackOwner owner = default
    )
    {
        ArgumentNullException.ThrowIfNull(montage);
        AnimationGuards.RequireFinite(speed, nameof(speed));
        var handle = montage.Handle;
        if (handle == 0)
            throw new AnimationPlayException(
                AnimationPlayError.MontageNotLoaded,
                $"Montage2D asset '{montage.AssetRef}' is not loaded."
            );

        unsafe
        {
            FfiPlaybackHandle result;
            var status = NativeMethods.acacia_animator2d_play_montage_authored(
                Entity,
                handle,
                speed,
                owner.Value,
                (nint)(&result)
            );
            GC.KeepAlive(montage);
            Animator2DException.ThrowIfFailed(status, "Animator2D montage play failed");
            return NewPlayback(result);
        }
    }

    /// <summary>Returns true if a montage actively holds <paramref name="slot"/>.</summary>
    public bool IsMontageActive(AnimationSlot slot)
    {
        if (string.IsNullOrWhiteSpace(slot.Name))
            throw new ArgumentException("Animation slot is empty.", nameof(slot));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(slot.Name);
        unsafe
        {
            byte result;
            fixed (byte* ptr = bytes)
            {
                Animator2DException.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_is_montage_active(Entity, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Animator2D montage active query failed"
                );
            }
            return Animation2DInterop.ReadBoolByte(result, nameof(IsMontageActive));
        }
    }

    /// <summary>Jump to <paramref name="section"/> within an active montage playback.</summary>
    public void JumpToMontageSection(PlaybackHandle handle, MontageSection section)
    {
        RequireHandle(handle, nameof(handle));
        if (string.IsNullOrWhiteSpace(section.Name))
            throw new ArgumentException("Montage section is empty.", nameof(section));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(section.Name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                MontageSectionException.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_montage_jump(Entity, Ffi(handle), (nint)ptr, bytes.Length),
                    "Animator2D montage section jump failed"
                );
            }
        }
    }

    /// <summary>Override a float parameter until <paramref name="owner"/> is released.</summary>
    public void Set(PlaybackOwner owner, AnimationFloat parameter, float value)
    {
        RequireOwner(owner, nameof(owner));
        RequireParameter(parameter.Name, nameof(parameter));
        AnimationGuards.RequireFinite(value, nameof(value));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(parameter.Name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                Animator2DException.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_set_owned_float(
                        Entity,
                        owner.Value,
                        (nint)ptr,
                        bytes.Length,
                        value
                    ),
                    "Animator2D owned float override failed"
                );
            }
        }
    }

    /// <summary>Override a bool parameter until <paramref name="owner"/> is released.</summary>
    public void Set(PlaybackOwner owner, AnimationBool parameter, bool value)
    {
        RequireOwner(owner, nameof(owner));
        RequireParameter(parameter.Name, nameof(parameter));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(parameter.Name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                Animator2DException.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_set_owned_bool(
                        Entity,
                        owner.Value,
                        (nint)ptr,
                        bytes.Length,
                        value ? (byte)1 : (byte)0
                    ),
                    "Animator2D owned bool override failed"
                );
            }
        }
    }

    /// <summary>Override an int parameter until <paramref name="owner"/> is released.</summary>
    public void Set(PlaybackOwner owner, AnimationInt parameter, int value)
    {
        RequireOwner(owner, nameof(owner));
        RequireParameter(parameter.Name, nameof(parameter));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(parameter.Name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                Animator2DException.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_set_owned_int(Entity, owner.Value, (nint)ptr, bytes.Length, value),
                    "Animator2D owned int override failed"
                );
            }
        }
    }

    private static void RequireState(AnimationState state, string argumentName)
    {
        if (state.Channel.IsEmpty)
            throw new ArgumentException("Animation state is empty.", argumentName);
    }

    private static void RequireOwner(PlaybackOwner owner, string argumentName)
    {
        if (owner == PlaybackOwner.None)
            throw new ArgumentException("Playback owner is empty.", argumentName);
    }
}
