using System.Numerics;

namespace Acacia.Engine.Cameras2D;

[Icon(EditorIcons.Camera)]
public sealed partial class CameraFollow2D : AcaciaScript2D, ILateUpdate
{
    public Transform2D? Target;
    public Vector2 Offset;
    public float Damping = 12.0f;

    public void LateUpdate()
    {
        if (Target is not { IsAlive: true } target)
            return;

        var desired = target.WorldPosition + Offset;
        Transform2D.WorldPosition = DampedMove(Transform2D.WorldPosition, desired, Time.DeltaTime, Damping);
    }

    internal static Vector2 DampedMove(Vector2 current, Vector2 target, float deltaTime, float damping)
    {
        RuntimeReferenceGuards.RequireFinite(current, nameof(current));
        RuntimeReferenceGuards.RequireFinite(target, nameof(target));
        RuntimeReferenceGuards.RequireFinite(deltaTime, nameof(deltaTime));
        RuntimeReferenceGuards.RequireFinite(damping, nameof(damping));
        if (deltaTime < 0.0f)
            throw new ArgumentOutOfRangeException(nameof(deltaTime), deltaTime, "Delta time must be non-negative.");
        if (damping < 0.0f)
            throw new ArgumentOutOfRangeException(nameof(damping), damping, "Damping must be non-negative.");

        if (damping == 0.0f)
            return target;

        var alpha = 1.0f - MathF.Exp(-damping * deltaTime);
        return Vector2.Lerp(current, target, alpha);
    }
}
