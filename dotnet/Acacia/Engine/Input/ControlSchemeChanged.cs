namespace Acacia.Engine.Input;

/// <summary>Describes a control scheme change.</summary>
public readonly record struct ControlSchemeChanged(InputUser User, ControlScheme Previous, ControlScheme Current);
