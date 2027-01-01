namespace Acacia.Engine.Physics;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>Thrown when the engine refuses a call on a character controller.</summary>
public sealed class CharacterControllerException : InvalidOperationException
{
    /// <summary>Why the engine refused the call.</summary>
    public CharacterControllerError Error { get; }

    internal CharacterControllerException(CharacterControllerError error, string message)
        : base(message)
    {
        Error = error;
    }

    /// <summary>The exception for a native <paramref name="status"/> that is not success.</summary>
    internal static InvalidOperationException From(StatusCode status, string message) =>
        status switch
        {
            StatusCode.EntityDead => new CharacterControllerException(CharacterControllerError.DeadNode, message),
            StatusCode.ComponentNotFound => new CharacterControllerException(
                CharacterControllerError.MissingController,
                message
            ),
            StatusCode.InternalError => new CharacterControllerException(
                CharacterControllerError.MissingMotionBuffer,
                message
            ),
            _ => new InvalidOperationException(message),
        };
}
#endif
