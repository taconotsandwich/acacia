namespace Acacia.Engine;

/// <summary>A detached snapshot of one action event subscription in call order.</summary>
public readonly record struct InputHandlerInfo(
    int UserIndex,
    ulong ActionId,
    string Event,
    string Owner,
    int ExecutionOrder,
    string Method,
    bool Enabled
);
