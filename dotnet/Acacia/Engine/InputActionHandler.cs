namespace Acacia.Engine;

/// <summary>Handles one event of an input action.</summary>
public delegate void InputActionHandler<T>(in InputActionContext<T> context);
