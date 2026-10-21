namespace Acacia.Engine;

/// <summary>A generated or manually declared input action map handle.</summary>
public readonly record struct InputActionMap(string Name);

/// <summary>Describes the options for creating an input context.</summary>
public readonly struct InputContextOptions
{
    /// <summary>The display name of this context.</summary>
    public string Name { get; init; } = string.Empty;

    /// <summary>Priority for ordering contexts on the stack. Higher values are evaluated first.</summary>
    public int Priority { get; init; }

    /// <summary>The action map activated by this context.</summary>
    public InputActionMap Map { get; init; }

    /// <summary>Controls hidden from lower contexts.</summary>
    public InputBlocking Blocking { get; init; } = InputBlocking.BoundControls;

    public InputContextOptions()
    {
    }
}

/// <summary>
/// Represents an active input context on the context stack. Disposing the context
/// removes it from the stack; ending the script session that pushed it removes it
/// as well.
/// </summary>
public sealed class InputContext : IDisposable
{
    private readonly uint _contextId;
    private readonly InputSession _session;
    private bool _disposed;

    internal InputContext(uint contextId, InputSession session)
    {
        _contextId = contextId;
        _session = session;
    }

    internal uint Id => _contextId;

    /// <summary>Whether this context is still on the stack.</summary>
    public bool IsValid => !_disposed && _contextId != uint.MaxValue && !_session.HasEnded;

    public void Dispose()
    {
        if (IsValid)
            NativeMethods.acacia_input_pop_context(_contextId);
        _disposed = true;
    }
}
