namespace Acacia.Engine.Input;

/// <summary>A binding, rebind or processor override was refused.</summary>
public sealed class BindingException : InvalidOperationException
{
    internal BindingException(BindingError error, string message)
        : base(message) => Error = error;

    /// <summary>What was wrong.</summary>
    public BindingError Error { get; }
}
