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

    public bool Equals(InputUser other) => _slot == other._slot;

    public override bool Equals(object? obj) => obj is InputUser other && Equals(other);

    public override int GetHashCode() => _slot;

    public static bool operator ==(InputUser left, InputUser right) => left.Equals(right);

    public static bool operator !=(InputUser left, InputUser right) => !left.Equals(right);

    public override string ToString() => _slot > 0 ? $"InputUser({Index})" : "InputUser(none)";
}
