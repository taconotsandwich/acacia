namespace Acacia.Engine.Physics;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>Thrown when the engine refuses a call on the physics world.</summary>
public sealed class PhysicsException : InvalidOperationException
{
    /// <summary>Why the engine refused the call.</summary>
    public PhysicsError Error { get; }

    internal PhysicsException(PhysicsError error, string message)
        : base(message)
    {
        Error = error;
    }

    /// <summary>The exception for a native <paramref name="status"/> that is not success.</summary>
    internal static InvalidOperationException From(StatusCode status, string message) =>
        status switch
        {
            StatusCode.InternalError or StatusCode.ComponentNotFound => new PhysicsException(
                PhysicsError.MissingPhysicsWorld,
                message
            ),
            _ => new InvalidOperationException(message),
        };
}
#endif
