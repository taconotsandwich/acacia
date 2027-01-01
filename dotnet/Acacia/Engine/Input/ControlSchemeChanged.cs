namespace Acacia.Engine.Input;

/// <summary>A user's active control scheme changed.</summary>
/// <param name="User">The user whose scheme changed.</param>
/// <param name="Previous">The scheme before, or <see cref="ControlScheme.None"/>.</param>
/// <param name="Current">The scheme now.</param>
/// <param name="Frame">The input frame the scheme changed in.</param>
public readonly record struct ControlSchemeChanged(
    InputUser User,
    ControlScheme Previous,
    ControlScheme Current,
    ulong Frame
);
