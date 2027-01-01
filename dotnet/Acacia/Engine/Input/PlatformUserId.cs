namespace Acacia.Engine.Input;

/// <summary>Names a user of the platform, such as a console's account. <c>default</c> names no user.</summary>
public readonly record struct PlatformUserId
{
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="value"/> is 0, which names no user.</exception>
    public PlatformUserId(ulong value)
    {
        ArgumentOutOfRangeException.ThrowIfZero(value);
        Value = value;
    }

    /// <summary>No platform user.</summary>
    public static PlatformUserId None => default;

    /// <summary>The platform's number for the user; 0 for <see cref="None"/>.</summary>
    public ulong Value { get; }

    public bool IsNone => Value == 0;

    internal static PlatformUserId FromNative(ulong value) => value == 0 ? None : new(value);
}
