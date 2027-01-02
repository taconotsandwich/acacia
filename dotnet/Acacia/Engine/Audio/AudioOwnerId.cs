namespace Acacia.Engine.Audio;

/// <summary>
/// A game object registered with <see cref="Audio.RegisterOwner"/>. An id is never given out twice, so a released one
/// stays stale for good.
/// </summary>
public readonly record struct AudioOwnerId
{
    internal AudioOwnerId(ulong value) => Value = value;

    public ulong Value { get; }

    internal static AudioOwnerId? FromNative(ulong value) => value == 0 ? null : new(value);
}
