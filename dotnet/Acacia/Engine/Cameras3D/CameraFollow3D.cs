using System.Numerics;

namespace Acacia.Engine.Cameras3D;

[Icon(EditorIcons.Camera)]
public sealed partial class CameraFollow3D : AcaciaScript3D, ILateUpdate
{
    public Transform3D? Target;
    public Vector3 Offset = new(0.0f, 4.0f, -8.0f);
    public float Damping = 12.0f;

    public void LateUpdate()
    {
        if (Target is not { IsAlive: true } target)
            return;

        var desired = target.WorldPosition + Offset;
        Transform3D.WorldPosition = DampedMove(Transform3D.WorldPosition, desired, Time.DeltaTime, Damping);
    }

    internal static Vector3 DampedMove(Vector3 current, Vector3 target, float deltaTime, float damping)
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
        return Vector3.Lerp(current, target, alpha);
    }
}
