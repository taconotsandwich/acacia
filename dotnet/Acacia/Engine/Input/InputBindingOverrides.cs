namespace Acacia.Engine.Input;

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
        try
        {
            return Read(default, RuntimeReferenceGuards.StrictUtf8.GetBytes(toml));
        }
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
            InputBindingNative.Require(
                text is null
                    ? NativeMethods.acacia_input_binding_overrides_save(user.Index, (IntPtr)(&summary), IntPtr.Zero, 0)
                    : NativeMethods.acacia_input_binding_overrides_parse(
                        (IntPtr)textPtr,
                        text.Length,
                        (IntPtr)(&summary),
                        IntPtr.Zero,
                        0
                    )
            );
            InputBindingOverrideIssue[] issues = new InputBindingOverrideIssue[summary.Issues];
            fixed (InputBindingOverrideIssue* issuePtr = issues)
            {
                InputBindingNative.Require(
                    text is null
                        ? NativeMethods.acacia_input_binding_overrides_save(
                            user.Index,
                            (IntPtr)(&summary),
                            (IntPtr)issuePtr,
                            issues.Length
                        )
                        : NativeMethods.acacia_input_binding_overrides_parse(
                            (IntPtr)textPtr,
                            text.Length,
                            (IntPtr)(&summary),
                            (IntPtr)issuePtr,
                            issues.Length
                        )
                );
            }
            if (summary.Issues != issues.Length)
                throw new InvalidOperationException("Input overrides changed while reading.");
            return new(
                InputNames.Read(summary.Toml),
                summary.Count,
                Array.ConvertAll(issues, issue => new InputOverrideIssue(
                    InputNames.Read(issue.Key),
                    InputNames.Read(issue.Reason)
                ))
            );
        }
    }
}
