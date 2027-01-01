namespace Acacia.Engine.Physics;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>Thrown when the engine refuses a call on a rigidbody.</summary>
public sealed class RigidbodyException : InvalidOperationException
{
    /// <summary>Why the engine refused the call.</summary>
    public RigidbodyError Error { get; }

    internal RigidbodyException(RigidbodyError error, string message)
        : base(message)
    {
        Error = error;
    }

    /// <summary>The exception for a native <paramref name="status"/> that is not success.</summary>
    internal static InvalidOperationException From(StatusCode status, string message) =>
        status switch
        {
            StatusCode.EntityDead or StatusCode.ComponentNotFound => new RigidbodyException(
                RigidbodyError.MissingRigidbody,
                message
            ),
            StatusCode.InternalError => new RigidbodyException(RigidbodyError.MissingPhysicsWorld, message),
            _ => new InvalidOperationException(message),
        };
}
#endif
