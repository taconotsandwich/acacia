using System.Numerics;

namespace Acacia.Engine.Tweening;

/// <summary>
/// Lightweight handle to an active tween. Value type, 8 bytes, passed in
/// registers on all target platforms. A stale handle (generation mismatch)
/// silently no-ops on all methods.
/// </summary>
public readonly partial struct TweenHandle : IEquatable<TweenHandle>
{
    private readonly TweenPlayback? _playback;
    internal TweenHandle(TweenPlayback playback) { _playback = playback; Index = uint.MaxValue; Generation = 0; }
    internal readonly uint Index;
    internal readonly uint Generation;

    internal TweenHandle(uint index, uint generation)
    {
        Index = index;
        Generation = generation;
    }

    public static TweenHandle Invalid => new(uint.MaxValue, uint.MaxValue);

    public bool IsActive
    {
        get
        {
            if (_playback is not null) return _playback.Snapshot().Result is null;
            unsafe
            {
                byte active = 0;
                StatusCode status = NativeMethods.acacia_tween_is_active(Index, Generation, (IntPtr)(&active));
                ThrowIfFatal(status, "Tween IsActive failed");
                return ReadBoolByte(active, nameof(IsActive));
            }
        }
    }

    public TweenHandle SetEase(Ease ease)
    {
        TweenGuards.RequireEase(ease, nameof(ease));
        StatusCode status = NativeMethods.acacia_tween_set_ease(Index, Generation, (byte)ease);
        ThrowIfFatal(status, "Tween SetEase failed");
        return this;
    }

    public TweenHandle SetDelay(float delay)
    {
        TweenGuards.RequireDelay(delay, nameof(delay));
        StatusCode status = NativeMethods.acacia_tween_set_delay(Index, Generation, delay);
        ThrowIfFatal(status, "Tween SetDelay failed");
        return this;
    }

    public TweenHandle SetLoops(int count, LoopMode mode = LoopMode.Loop)
    {
        if (count < 0)
            throw new ArgumentOutOfRangeException(nameof(count), count, "Loop count must be non-negative.");
        TweenGuards.RequireLoopMode(mode, nameof(mode));
        StatusCode status = NativeMethods.acacia_tween_set_loops(
            Index, Generation, (uint)count, (byte)mode);
        ThrowIfFatal(status, "Tween SetLoops failed");
        return this;
    }

    public TweenHandle SetFrom(Vector3 from)
    {
        TweenGuards.RequireVector3(from, nameof(from));
        return SetFromCore(TweenValueKind.Vector3, from.X, from.Y, from.Z, 0);
    }

    public TweenHandle SetFrom(float from)
    {
        TweenGuards.RequireFloat(from, nameof(from));
        return SetFromCore(TweenValueKind.Scalar, from, 0, 0, 0);
    }

    public TweenHandle SetFrom(Vector4 from)
    {
        TweenGuards.RequireVector4(from, nameof(from));
        return SetFromCore(TweenValueKind.Vector4, from.X, from.Y, from.Z, from.W);
    }

    public TweenHandle SetFrom(Quaternion from)
    {
        TweenGuards.RequireQuaternion(from, nameof(from));
        return SetFromCore(TweenValueKind.Quaternion, from.X, from.Y, from.Z, from.W);
    }

    private TweenHandle SetFromCore(TweenValueKind kind, float x, float y, float z, float w)
    {
        StatusCode status = NativeMethods.acacia_tween_set_from_typed(
            Index, Generation, (byte)kind, x, y, z, w);
        if (status == StatusCode.InvalidArgument)
            throw new ArgumentException("The start value type must match the tween target.", "from");
        ThrowIfFatal(status, "Tween SetFrom failed");
        return this;
    }

    public TweenHandle OnComplete(Action callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        if (_playback is not null) { _playback.OnComplete(callback); return this; }
        ulong callbackId = TweenCallbackRegistry.Register(callback);
        StatusCode status = NativeMethods.acacia_tween_set_on_complete(
            Index, Generation, callbackId);
        if (status != StatusCode.Ok)
        {
            // Stale slot: drop the orphaned delegate to avoid leaking.
            TweenCallbackRegistry.Take(callbackId);
            ThrowIfFatal(status, "Tween OnComplete failed");
        }
        return this;
    }

    public void Pause()
    {
        if (_playback is not null) { _playback.Lease.Control(0); return; }
        StatusCode status = NativeMethods.acacia_tween_pause(Index, Generation);
        ThrowIfFatal(status, "Tween Pause failed");
    }

    public void Resume()
    {
        if (_playback is not null) { _playback.Lease.Control(1); return; }
        StatusCode status = NativeMethods.acacia_tween_resume(Index, Generation);
        ThrowIfFatal(status, "Tween Resume failed");
    }

    public void Kill()
    {
        if (_playback is not null) { _playback.Lease.Control(2); return; }
        StatusCode status = NativeMethods.acacia_tween_kill(Index, Generation);
        ThrowIfFatal(status, "Tween Kill failed");
    }

    /// <summary>Jump to t=1.0 immediately and fire OnComplete if registered.</summary>
    public void Complete()
    {
        if (_playback is not null) { _playback.Lease.Control(4); return; }
        StatusCode status = NativeMethods.acacia_tween_complete(Index, Generation);
        ThrowIfFatal(status, "Tween Complete failed");
    }

    public bool Equals(TweenHandle other)
        => ReferenceEquals(_playback, other._playback) && Index == other.Index && Generation == other.Generation;

    public override bool Equals(object? obj) => obj is TweenHandle h && Equals(h);
    public override int GetHashCode() => HashCode.Combine(_playback, Index, Generation);
    public static bool operator ==(TweenHandle a, TweenHandle b) => a.Equals(b);
    public static bool operator !=(TweenHandle a, TweenHandle b) => !a.Equals(b);

    private static void ThrowIfFatal(StatusCode status, string message)
    {
        if (status == StatusCode.Ok) return;
        // Stale handles silently no-op per spec 7f section 5.6. Other non-Ok
        // codes signal programmer bugs and surface as exceptions.
        if (status == StatusCode.InvalidHandle) return;
        throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }

    private static bool ReadBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new InvalidOperationException($"{name} returned invalid boolean byte {value}.");
        return value != 0;
    }
}
