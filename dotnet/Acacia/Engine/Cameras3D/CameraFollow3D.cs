using System.Numerics;
using Acacia.Engine.Cameras;

namespace Acacia.Engine.Cameras3D;

[Icon(EditorIcons.Camera)]
public sealed partial class CameraFollow3D : AcaciaScript3D, ILateUpdate
{
    public Transform3D? Target;
    public Vector3 Offset = new(0.0f, 4.0f, -8.0f);
    public float Damping = 12.0f;

    void ILateUpdate.LateUpdate()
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
        return CameraBrainCore.TryDampingAlpha(deltaTime, damping, out float alpha)
            ? Vector3.Lerp(current, target, alpha)
            : target;
    }
}
