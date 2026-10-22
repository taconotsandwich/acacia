namespace Acacia.Engine;

/// <summary>A generated or manually declared input action map handle.</summary>
public readonly struct InputActionMap : IEquatable<InputActionMap>
{
    private readonly string? _name;
    public string Name => _name ?? string.Empty;
    public ulong Id { get; }

    internal InputActionMap(ulong id, string name)
    {
        Id = id;
        _name = name;
    }

    public bool Equals(InputActionMap other) => Id == other.Id;
    public override bool Equals(object? obj) => obj is InputActionMap other && Equals(other);
    public override int GetHashCode() => Id.GetHashCode();
    public static bool operator ==(InputActionMap left, InputActionMap right) => left.Equals(right);
    public static bool operator !=(InputActionMap left, InputActionMap right) => !left.Equals(right);
}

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
    private readonly int _userIndex;
    private readonly uint _contextId;
    private readonly InputSession _session;
    private bool _disposed;

    internal InputContext(int userIndex, uint contextId)
    {
        _userIndex = userIndex;
        _contextId = contextId;
    }

    internal uint Id => _contextId;

    /// <summary>Whether this context is still on the stack.</summary>
    public bool IsValid => !_disposed && _contextId != uint.MaxValue && !_session.HasEnded;

    public void Dispose()
    {
        if (!_disposed && _contextId != uint.MaxValue)
        {
            NativeMethods.acacia_input_pop_context(_userIndex, _contextId);
            _disposed = true;
        }
    }
}
