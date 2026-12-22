using System.Numerics;
using Acacia.Engine.Cameras;

namespace Acacia.Engine.Cameras2D;

[Icon(EditorIcons.Camera)]
public sealed partial class CameraFollow2D : AcaciaScript2D, ILateUpdate
{
    public Transform2D? Target;
    public Vector2 Offset;
    public float Damping = 12.0f;

    void ILateUpdate.LateUpdate()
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
        return CameraBrainCore.TryDampingAlpha(deltaTime, damping, out float alpha)
            ? Vector2.Lerp(current, target, alpha)
            : target;
    }
}
