namespace Acacia.Engine.UI;

/// <summary>The UI refused a call, which changed nothing.</summary>
public sealed class UICommandException : InvalidOperationException
{
    private const uint NoError = uint.MaxValue;

    /// <summary>Why the call was refused.</summary>
    public UICommandError Error { get; }

    private UICommandException(UICommandError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// What a native UI call failed with, by its reason, or <see langword="null"/> when the UI named none. Reading it
    /// forgets it.
    /// </summary>
    internal static UICommandException? TakeLast(string message)
    {
        uint error = NativeMethods.acacia_ui_last_error();
        return error == NoError ? null : new UICommandException((UICommandError)error, message);
    }
}
