namespace Acacia.Engine.Cloth;

/// <summary>Thrown when the engine refuses a call on a cloth.</summary>
public sealed class ClothConfigException : InvalidOperationException
{
    /// <summary>Why the engine refused the call.</summary>
    public ClothConfigError Error { get; }

    internal ClothConfigException(ClothConfigError error, string message)
        : base(message)
    {
        Error = error;
    }

    /// <summary>The exception for a native <paramref name="status"/> that is not success.</summary>
    internal static InvalidOperationException From(StatusCode status, string message) =>
        status switch
        {
            StatusCode.EntityDead or StatusCode.ComponentNotFound => new ClothConfigException(
                ClothConfigError.MissingCloth,
                message
            ),
            _ => new InvalidOperationException(message),
        };
}
