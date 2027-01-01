namespace Acacia.Engine.Input;

/// <summary>A text input session refused a request.</summary>
public sealed class TextInputException : InvalidOperationException
{
    internal TextInputException(TextInputError error, string message)
        : base(message) => Error = error;

    /// <summary>What was wrong.</summary>
    public TextInputError Error { get; }
}
