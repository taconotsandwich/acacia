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

/// <summary>
/// A map pushed onto one user's context stack by <see cref="InputUser.PushContext"/>.
/// Ending the script session that pushed it pops it as well.
/// </summary>
public readonly struct InputContext
{
    // Null for default(InputContext), which names no context.
    private readonly InputSession? _session;
    private readonly int _userIndex;
    private readonly uint _id;

    internal InputContext(InputSession session, int userIndex, uint id, InputActionMap map)
    {
        _session = session;
        _userIndex = userIndex;
        _id = id;
        Map = map;
    }

    /// <summary>The map this context activates.</summary>
    public InputActionMap Map { get; }

    /// <summary>
    /// Whether the context is still on its user's stack. A context that a higher
    /// <see cref="InputBlocking.All"/> context hides is still on the stack, and resolves again
    /// once that context is popped.
    /// </summary>
    public bool IsActive
    {
        get
        {
            if (_session is null || _session.HasEnded)
                return false;
            byte active = NativeMethods.acacia_input_context_is_active(_userIndex, _id);
            InputGuards.RequireBoolByte(active, nameof(IsActive));
            return active != 0;
        }
    }

    internal uint Id => _id;

    /// <summary>Removes the context from its user's stack. Popping a context that is no longer active does nothing.</summary>
    public void Pop()
    {
        if (_session is null || _session.HasEnded)
            return;
        // Ids are never reused on a stack, so a stale id pops nothing; the native
        // side reports that as InvalidArgument, which is the idempotent case.
        _ = NativeMethods.acacia_input_pop_context(_userIndex, _id);
    }
}
