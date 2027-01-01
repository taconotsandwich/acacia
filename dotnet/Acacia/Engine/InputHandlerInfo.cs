namespace Acacia.Engine;

/// <summary>A detached snapshot of one action event subscription in call order.</summary>
internal readonly record struct InputHandlerInfo(
    int UserIndex,
    Input.ActionId ActionId,
    string Event,
    string Owner,
    int ExecutionOrder,
    string Method,
    bool Enabled
);
