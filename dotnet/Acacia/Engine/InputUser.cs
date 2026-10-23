namespace Acacia.Engine;

/// <summary>A local player. Index 0 is the primary user, which always exists.</summary>
public readonly struct InputUser : IEquatable<InputUser>
{
    // The index plus one, so default(InputUser) names no user.
    private readonly int _slot;

    internal InputUser(int index) => _slot = index + 1;

    /// <summary>The user's stable index: 0 is the primary user, and default(InputUser) has -1.</summary>
    public int Index => _slot - 1;

    /// <summary>Whether the user exists. default(InputUser) and removed users are invalid.</summary>
    public bool IsValid
    {
        get
        {
            if (_slot <= 0)
                return false;
            byte valid = NativeMethods.acacia_input_user_is_valid(Index);
            InputGuards.RequireBoolByte(valid, nameof(IsValid));
            return valid != 0;
        }
    }

    /// <summary>Whether this is the primary user.</summary>
    public bool IsPrimary => _slot == 1;

    /// <summary>
    /// Activates <paramref name="map"/> for this user until the returned context is popped or the
    /// script session ends. Contexts resolve from the highest priority down, and equal priorities
    /// resolve the newest first; <paramref name="blocking"/> decides what lower contexts still see.
    /// </summary>
    public InputContext PushContext(InputActionMap map, int priority = 0,
                                    InputBlocking blocking = InputBlocking.BoundControls)
    {
        if (_slot <= 0)
            throw new InvalidOperationException("Input user is default; take users from Input.");
        InputGuards.RequireName(map.Name, nameof(map));
        if (!Enum.IsDefined(blocking))
            throw new ArgumentOutOfRangeException(nameof(blocking), blocking, "Invalid input blocking mode.");
        return InputSession.Current.PushContext(Index, map, priority, blocking);
    }

    /// <summary>
    /// Copies retained intents after a user-local sequence, oldest first, without consuming them.
    /// Returns the available count; at most destination.Length entries are written.
    /// Retention is bounded, so slow readers can miss overwritten entries.
    /// </summary>
    public int ReadTrace(ulong since, Span<InputIntent> destination)
    {
        if (_slot <= 0)
            throw new InvalidOperationException("Input user is default; take users from Input.");
        return InputIntentReads.Trace(Index, since, destination);
    }

    public bool Equals(InputUser other) => _slot == other._slot;

    public override bool Equals(object? obj) => obj is InputUser other && Equals(other);

    public override int GetHashCode() => _slot;

    public static bool operator ==(InputUser left, InputUser right) => left.Equals(right);

    public static bool operator !=(InputUser left, InputUser right) => !left.Equals(right);

    public override string ToString() => _slot > 0 ? $"InputUser({Index})" : "InputUser(none)";
}
