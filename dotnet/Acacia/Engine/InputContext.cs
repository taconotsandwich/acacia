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

    /// <summary>Action maps to activate within this context.</summary>
    public InputActionMap[] Maps { get; init; } = Array.Empty<InputActionMap>();

    /// <summary>Whether this context consumes all input, preventing propagation to lower-priority contexts.</summary>
    public bool ConsumeAll { get; init; }

    /// <summary>Whether this context is modal, blocking input to contexts beneath it.</summary>
    public bool Modal { get; init; }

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

    /// <summary>The consumer bit assigned to this context, used for input consumption tracking.</summary>
    public int ConsumerBit
    {
        get
        {
            if (!IsValid)
                throw new ObjectDisposedException(nameof(InputContext));
            int bit = NativeMethods.acacia_input_context_consumer_bit(_contextId);
            if (bit < 0)
                throw new InvalidOperationException("Input context consumer bit read failed.");
            return bit;
        }
    }

    public void Dispose()
    {
        if (IsValid)
            NativeMethods.acacia_input_pop_context(_contextId);
        _disposed = true;
    }
}
