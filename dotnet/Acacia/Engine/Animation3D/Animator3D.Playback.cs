#nullable enable
using System.Numerics;
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

public sealed partial class Animator3D
{
    // -----------------------------------------------------------------------
    // State playback
    // -----------------------------------------------------------------------

    /// <summary>
    /// Ask a state's channel to show it. The channel applies the request in its next
    /// evaluation; the playback is valid at once and reads the outcome.
    /// </summary>
    /// <param name="state">The state, as the builder's AddState returned it.</param>
    /// <param name="fade">The blend from the pose shown. The default cuts.</param>
    /// <param name="restart">What happens when the state already shows.</param>
    /// <param name="sync">Where the state's clips start.</param>
    /// <param name="owner">Who is running this playback, if anyone.</param>
    public AnimationPlayback PlayState(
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
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_play_state(
                    Entity.Inner,
                    state.Channel.Value,
                    state.Index,
                    fade.Seconds,
                    fade.Curve.Wire,
                    (byte)restart,
                    (byte)sync,
                    owner.Value,
                    (nint)(&result)
                ),
                "State play failed"
            );
            return NewPlayback(result);
        }
    }

    internal AnimationPlayback Then(
        PlaybackHandle predecessor,
        AnimationState state,
        AnimationFade fade,
        float earlyFade,
        AnimationSync sync
    )
    {
        RequireState(state, nameof(state));
        RequireFade(fade, nameof(fade));
        AnimationGraph.RequireFinite(earlyFade, nameof(earlyFade));
        AnimationGraph.RequireNonNegative(earlyFade, nameof(earlyFade));
        EnumGuards.ThrowIfUndefined(sync, nameof(sync));
        unsafe
        {
            FfiPlaybackHandle result;
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_then_state(
                    Entity.Inner,
                    Ffi(predecessor),
                    state.Channel.Value,
                    state.Index,
                    fade.Seconds,
                    fade.Curve.Wire,
                    earlyFade,
                    (byte)sync,
                    (nint)(&result)
                ),
                "State follow-on failed"
            );
            return NewPlayback(result);
        }
    }

    /// <summary>
    /// Move the state's clips to <paramref name="normalizedTime"/> of their duration, if
    /// it is the state shown when its channel next evaluates. Silent by default, for a
    /// scrub that must not fire gameplay events.
    /// </summary>
    public void SeekState(
        AnimationState state,
        float normalizedTime,
        AnimationSeekEvents events = AnimationSeekEvents.Silent
    )
    {
        RequireState(state, nameof(state));
        AnimationGraph.RequireFinite(normalizedTime, nameof(normalizedTime));
        EnumGuards.ThrowIfUndefined(events, nameof(events));
        ThrowIfFailed(
            NativeMethods.acacia_animator3d_seek_state(
                Entity.Inner,
                state.Channel.Value,
                state.Index,
                normalizedTime,
                (byte)events
            ),
            "State seek failed"
        );
    }

    private AnimationPlayback NewPlayback(FfiPlaybackHandle result)
    {
        var playback = new PlaybackHandle(result.Id);
        if (!playback.IsValid)
            throw new InvalidOperationException("State play returned an invalid handle.");
        return new AnimationPlayback(this, playback);
    }

    private static void RequireState(AnimationState state, string argumentName)
    {
        // A state's identity is its channel and index; its name only reads back for people.
        if (state.Channel.IsEmpty)
            throw new ArgumentException("Animation state is empty.", argumentName);
    }

    private static void RequireFade(AnimationFade fade, string argumentName)
    {
        AnimationGraph.RequireFinite(fade.Seconds, argumentName);
        AnimationGraph.RequireNonNegative(fade.Seconds, argumentName);
        if (!fade.Curve.IsValid)
            throw new ArgumentOutOfRangeException(
                argumentName,
                fade.Curve,
                $"{argumentName} contains invalid Ease parameters."
            );
    }

    // -----------------------------------------------------------------------
    // Montage control
    // -----------------------------------------------------------------------

    /// <summary>
    /// Play a montage on this animator. The montage asset must already be loaded.
    /// The playback is valid at once, also from a behaviour whose commands apply later.
    /// </summary>
    /// <param name="montage">Loaded montage asset.</param>
    /// <param name="replacement">What happens to a montage already holding the slot.</param>
    /// <param name="speed">Playback speed multiplier; negative plays backwards.</param>
    /// <param name="owner">Who is running this montage, if anyone.</param>
    /// <param name="onOwnerExit">How the montage leaves when its owner is released.</param>
    public AnimationPlayback PlayMontage(
        AssetHandle<MontageAsset> montage,
        SlotReplacement replacement,
        float speed = 1f,
        PlaybackOwner owner = default,
        PlaybackStop onOwnerExit = PlaybackStop.BlendOut
    )
    {
        ArgumentNullException.ThrowIfNull(montage);
        EnumGuards.ThrowIfUndefined(replacement, nameof(replacement));
        EnumGuards.ThrowIfUndefined(onOwnerExit, nameof(onOwnerExit));
        AnimationGraph.RequireFinite(speed, nameof(speed));
        var handle = montage.Handle;
        if (handle == 0)
            throw new InvalidOperationException($"Montage asset '{montage.AssetRef}' is not loaded.");

        unsafe
        {
            FfiPlaybackHandle result;
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_play_montage(
                    Entity.Inner,
                    handle,
                    speed,
                    owner.Value,
                    (byte)replacement,
                    (byte)onOwnerExit,
                    (nint)(&result)
                ),
                "Montage play failed"
            );
            return MontagePlayback(result);
        }
    }

    /// <summary>
    /// Play a montage under the interruption policy authored on it: what happens to a
    /// montage already holding the slot, and how this one leaves when its owner is released.
    /// The montage asset must already be loaded. The playback is valid at once, also from a
    /// behaviour whose commands apply later.
    /// </summary>
    /// <param name="montage">Loaded montage asset.</param>
    /// <param name="speed">Playback speed multiplier; negative plays backwards.</param>
    /// <param name="owner">Who is running this montage, if anyone.</param>
    public AnimationPlayback PlayMontage(
        AssetHandle<MontageAsset> montage,
        float speed = 1f,
        PlaybackOwner owner = default
    )
    {
        ArgumentNullException.ThrowIfNull(montage);
        AnimationGraph.RequireFinite(speed, nameof(speed));
        var handle = montage.Handle;
        if (handle == 0)
            throw new InvalidOperationException($"Montage asset '{montage.AssetRef}' is not loaded.");

        unsafe
        {
            FfiPlaybackHandle result;
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_play_montage_authored(
                    Entity.Inner,
                    handle,
                    speed,
                    owner.Value,
                    (nint)(&result)
                ),
                "Montage play failed"
            );
            return MontagePlayback(result);
        }
    }

    private AnimationPlayback MontagePlayback(FfiPlaybackHandle result)
    {
        var playback = new PlaybackHandle(result.Id);
        if (!playback.IsValid)
            throw new InvalidOperationException("Montage play returned an invalid handle.");
        return new AnimationPlayback(this, playback);
    }

    /// <summary>Check if a montage holds the given slot. One that is only fading does not.</summary>
    public bool IsMontageActive(AnimationSlot slot)
    {
        RequireSlot(slot, nameof(slot));
        return IsSlotActiveByName(slot.Name);
    }

    internal bool IsSlotActiveByName(string slot)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(slot);
        unsafe
        {
            byte result;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_is_montage_active(
                        Entity.Inner,
                        (nint)ptr,
                        bytes.Length,
                        (nint)(&result)
                    ),
                    "Montage active query failed"
                );
            }
            return ReadBoolByte(result, nameof(IsMontageActive));
        }
    }

    /// <summary>
    /// Jump to a named section within an active montage. It stays active and
    /// completes when the sections it now follows end.
    /// </summary>
    public void JumpToMontageSection(PlaybackHandle handle, MontageSection section)
    {
        RequireHandle(handle, nameof(handle));
        RequireName(section.Name, nameof(section));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(section.Name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_montage_jump(Entity.Inner, Ffi(handle), (nint)ptr, bytes.Length),
                    "Montage section jump failed"
                );
            }
        }
    }

    // -----------------------------------------------------------------------
    // Playback handles
    // -----------------------------------------------------------------------

    /// <summary>
    /// Read a playback's result and remaining contribution. A target that is gone
    /// reads <see cref="PlaybackResult.TargetLost"/> instead of failing.
    /// </summary>
    public PlaybackStatus QueryPlayback(PlaybackHandle handle)
    {
        if (!handle.IsValid)
            return PlaybackStatus.Unknown;
        unsafe
        {
            FfiPlaybackStatus result;
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_query_playback(Entity.Inner, Ffi(handle), (nint)(&result)),
                "Playback query failed"
            );
            var playbackResult = (PlaybackResult)result.Result;
            var contribution = (PlaybackContribution)result.Contribution;
            EnumGuards.ThrowIfUndefined(playbackResult, nameof(PlaybackStatus.Result));
            EnumGuards.ThrowIfUndefined(contribution, nameof(PlaybackStatus.Contribution));
            return new PlaybackStatus(playbackResult, contribution);
        }
    }

    /// <summary>
    /// End a playback, whose result then reads <see cref="PlaybackResult.Cancelled"/>.
    /// One that has already ended keeps its result; an immediate stop still ends its fade.
    /// Nothing happens when the target is gone.
    /// </summary>
    public void StopPlayback(PlaybackHandle handle, PlaybackStop stop = PlaybackStop.BlendOut)
    {
        RequireHandle(handle, nameof(handle));
        EnumGuards.ThrowIfUndefined(stop, nameof(stop));
        ThrowIfFailed(
            NativeMethods.acacia_animator3d_stop_playback(Entity.Inner, Ffi(handle), (byte)stop),
            "Playback stop failed"
        );
    }

    /// <summary>
    /// Give up a handle and reclaim its result, which then reads
    /// <see cref="PlaybackResult.Unknown"/>. A running playback keeps playing.
    /// </summary>
    public void ReleasePlayback(PlaybackHandle handle)
    {
        RequireHandle(handle, nameof(handle));
        ThrowIfFailed(
            NativeMethods.acacia_animator3d_release_playback(Entity.Inner, Ffi(handle)),
            "Playback release failed"
        );
    }

    /// <summary>
    /// An owner has exited: stop its playbacks the way each was started, reclaim
    /// its results and withdraw its parameter overrides.
    /// </summary>
    public void ReleaseOwner(PlaybackOwner owner)
    {
        RequireOwner(owner, nameof(owner));
        ThrowIfFailed(
            NativeMethods.acacia_animator3d_release_playback_owner(Entity.Inner, owner.Value),
            "Playback owner release failed"
        );
    }

    // -----------------------------------------------------------------------
    // Owned parameters
    // -----------------------------------------------------------------------

    /// <summary>
    /// Override a parameter until <paramref name="owner"/> is released. When it
    /// leaves the previous value returns, unless something newer has been written.
    /// </summary>
    public void Set(PlaybackOwner owner, AnimationFloat parameter, float value)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        SetOwnedByName(owner, parameter.Name, value);
    }

    /// <inheritdoc cref="Set(PlaybackOwner, AnimationFloat, float)"/>
    public void Set(PlaybackOwner owner, AnimationBool parameter, bool value)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        SetOwnedByName(owner, parameter.Name, value);
    }

    /// <inheritdoc cref="Set(PlaybackOwner, AnimationFloat, float)"/>
    public void Set(PlaybackOwner owner, AnimationInt parameter, int value)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        SetOwnedByName(owner, parameter.Name, value);
    }

    /// <inheritdoc cref="Set(PlaybackOwner, AnimationFloat, float)"/>
    public void Set(PlaybackOwner owner, AnimationVector3 parameter, Vector3 value)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        SetOwnedByName(owner, parameter.Name, value);
    }

    internal void SetOwnedByName(PlaybackOwner owner, string name, float value)
    {
        RequireOwner(owner, nameof(owner));
        AnimationGraph.RequireFinite(value, nameof(value));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_set_owned_float(
                        Entity.Inner,
                        owner.Value,
                        (nint)ptr,
                        bytes.Length,
                        value
                    ),
                    $"Animation parameter '{name}' override failed"
                );
            }
        }
    }

    internal void SetOwnedByName(PlaybackOwner owner, string name, bool value)
    {
        RequireOwner(owner, nameof(owner));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_set_owned_bool(
                        Entity.Inner,
                        owner.Value,
                        (nint)ptr,
                        bytes.Length,
                        value ? (byte)1 : (byte)0
                    ),
                    $"Animation parameter '{name}' override failed"
                );
            }
        }
    }

    internal void SetOwnedByName(PlaybackOwner owner, string name, int value)
    {
        RequireOwner(owner, nameof(owner));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_set_owned_int(
                        Entity.Inner,
                        owner.Value,
                        (nint)ptr,
                        bytes.Length,
                        value
                    ),
                    $"Animation parameter '{name}' override failed"
                );
            }
        }
    }

    internal void SetOwnedByName(PlaybackOwner owner, string name, Vector3 value)
    {
        RequireOwner(owner, nameof(owner));
        AnimationGraph.RequireFinite(value, nameof(value));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        var native = new Vec3
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
        };
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_set_owned_vec3(
                        Entity.Inner,
                        owner.Value,
                        (nint)ptr,
                        bytes.Length,
                        (nint)(&native)
                    ),
                    $"Animation parameter '{name}' override failed"
                );
            }
        }
    }

    /// <summary>
    /// Find how the graph declares a parameter. This is the one synchronous check there is, since
    /// writes under deferred commands queue without validation.
    /// </summary>
    internal PoseParameterLookup FindParameter(string name, out AnimationParameterKind kind)
    {
        kind = default;
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            byte native;
            StatusCode status;
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.acacia_animator3d_parameter_kind(
                    Entity.Inner,
                    (nint)ptr,
                    bytes.Length,
                    (nint)(&native)
                );
            }

            switch (status)
            {
                case StatusCode.NotReady:
                    return PoseParameterLookup.GraphPending;
                case StatusCode.InvalidArgument:
                    return PoseParameterLookup.Unknown;
                default:
                    ThrowIfFailed(status, $"Animation parameter '{name}' lookup failed");
                    kind = (AnimationParameterKind)native;
                    return PoseParameterLookup.Found;
            }
        }
    }

    private static FfiPlaybackHandle Ffi(PlaybackHandle handle) => new() { Id = handle._id };

    private static void RequireHandle(PlaybackHandle handle, string argumentName)
    {
        if (!handle.IsValid)
            throw new ArgumentException("Playback handle is invalid.", argumentName);
    }

    private static void RequireOwner(PlaybackOwner owner, string argumentName)
    {
        if (owner == PlaybackOwner.None)
            throw new ArgumentException("Playback owner is empty.", argumentName);
    }
}
