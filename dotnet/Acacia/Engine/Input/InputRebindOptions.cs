namespace Acacia.Engine.Input;

/// <summary>How a rebind listens for the new control.</summary>
/// <param name="CancelWith">The control that ends the rebind without a change, or none.</param>
/// <param name="Timeout">How many seconds the rebind listens; 0 listens until it is canceled.</param>
/// <param name="Conflicts">What happens when another slot already uses the control.</param>
public readonly record struct InputRebindOptions(
    InputControlPath CancelWith = default,
    double Timeout = 0,
    InputConflictPolicy Conflicts = InputConflictPolicy.Reject
);
