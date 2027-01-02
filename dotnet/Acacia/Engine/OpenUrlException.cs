namespace Acacia.Engine;

/// <summary><see cref="Application.OpenUrl(string)"/> opened nothing.</summary>
public sealed class OpenUrlException : InvalidOperationException
{
    /// <summary>Why the URL was not opened.</summary>
    public OpenUrlError Error { get; }

    internal OpenUrlException(OpenUrlError error, string message)
        : base(message) => Error = error;
}
