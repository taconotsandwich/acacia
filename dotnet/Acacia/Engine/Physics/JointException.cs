namespace Acacia.Engine.Physics;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>Thrown when the engine refuses a call on a joint.</summary>
public sealed class JointException : InvalidOperationException
{
    /// <summary>Why the engine refused the call.</summary>
    public JointError Error { get; }

    internal JointException(JointError error, string message)
        : base(message)
    {
        Error = error;
    }

    /// <summary>The exception for a native <paramref name="status"/> that is not success.</summary>
    internal static InvalidOperationException From(StatusCode status, string message) =>
        status switch
        {
            StatusCode.EntityDead or StatusCode.ComponentNotFound => new JointException(
                JointError.MissingJoint,
                message
            ),
            _ => new InvalidOperationException(message),
        };
}
#endif
