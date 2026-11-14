namespace Acacia.Engine;

public readonly partial struct InputUser
{
    public InputUserBindings Bindings => new(new InputUser(RequireIndex()));
    public event InputRebindHandler RebindFinished
    {
        add => InputEventSubscription.Add(RequireIndex(), InputHandlerEvent.RebindFinished, value);
        remove => InputEventSubscription.Remove(Index, InputHandlerEvent.RebindFinished, value);
    }
}

public readonly struct InputUserBindings
{
    private readonly InputUser _user;
    internal InputUserBindings(InputUser user) => _user = user;
    public void ResetAll() => InputBindingNative.Require(NativeMethods.acacia_input_bindings_reset(_user.Index));

    public unsafe bool TryFindConflict(InputBindingSlot slot, InputControlPath path, out InputBindingSlot conflict)
    {
        if (!_user.IsValid || slot.User != _user) throw new ArgumentException("The slot must belong to this user.", nameof(slot));
        slot.RequireValid();
        if (path.IsNone) throw new ArgumentException("A conflict query needs a control path.", nameof(path));
        InputBindingKey key = slot.Key;
        InputBindingKey found = default;
        InputBindingNative.Require(NativeMethods.acacia_input_binding_conflict((IntPtr)(&key), path.Id, (IntPtr)(&found)));
        conflict = new(found);
        return found.ActionId != 0;
    }

    public InputBindingOverrides Save() => InputBindingOverrides.Save(_user);
    public unsafe void Load(InputBindingOverrides overrides)
    {
        ArgumentNullException.ThrowIfNull(overrides);
        byte[] text = RuntimeReferenceGuards.StrictUtf8.GetBytes(overrides.ToToml());
        fixed (byte* ptr = text)
            InputBindingNative.Require(NativeMethods.acacia_input_binding_overrides_load(_user.Index, (IntPtr)ptr, text.Length));
    }
}

public readonly record struct InputOverrideIssue(string Key, string Reason);

public sealed class InputBindingOverrides
{
    private readonly string _toml;
    public int Count { get; }
    public IReadOnlyList<InputOverrideIssue> Issues { get; }
    private InputBindingOverrides(string toml, int count, InputOverrideIssue[] issues)
    {
        _toml = toml;
        Count = count;
        Issues = Array.AsReadOnly(issues);
    }
    public string ToToml() => _toml;
    public static InputBindingOverrides Parse(string toml)
    {
        ArgumentNullException.ThrowIfNull(toml);
        try { return Read(default, RuntimeReferenceGuards.StrictUtf8.GetBytes(toml)); }
        catch (System.Text.EncoderFallbackException)
        {
            return new("[overrides]\n", 0, [new("", "invalid Unicode text")]);
        }
    }
    internal static InputBindingOverrides Save(InputUser user) => Read(user, null);

    private static unsafe InputBindingOverrides Read(InputUser user, byte[]? text)
    {
        InputOverrideSummary summary = default;
        fixed (byte* textPtr = text)
        {
            InputBindingNative.Require(text is null
                ? NativeMethods.acacia_input_binding_overrides_save(user.Index, (IntPtr)(&summary), IntPtr.Zero, 0)
                : NativeMethods.acacia_input_binding_overrides_parse((IntPtr)textPtr, text.Length, (IntPtr)(&summary), IntPtr.Zero, 0));
            InputBindingOverrideIssue[] issues = new InputBindingOverrideIssue[summary.Issues];
            fixed (InputBindingOverrideIssue* issuePtr = issues)
            {
                InputBindingNative.Require(text is null
                    ? NativeMethods.acacia_input_binding_overrides_save(user.Index, (IntPtr)(&summary), (IntPtr)issuePtr, issues.Length)
                    : NativeMethods.acacia_input_binding_overrides_parse((IntPtr)textPtr, text.Length, (IntPtr)(&summary), (IntPtr)issuePtr, issues.Length));
            }
            if (summary.Issues != issues.Length) throw new InvalidOperationException("Input overrides changed while reading.");
            return new(InputNames.Read(summary.Toml), summary.Count,
                Array.ConvertAll(issues, issue => new InputOverrideIssue(InputNames.Read(issue.Key), InputNames.Read(issue.Reason))));
        }
    }
}
