using System.Numerics;
using Acacia.Engine.Cameras;

namespace Acacia.Engine.Cameras3D;

/// <summary>
/// Moves this entity after a target. It runs in LateUpdate at execution order 1000: after every script that leaves its
/// order at 0, then <see cref="CameraConfiner3D"/> at 1100 and <see cref="CameraBrain3D"/> at 1200.
/// </summary>
[Icon(EditorIcons.Camera)]
[ExecutionOrder(CameraExecutionOrder.Follow)]
public sealed partial class CameraFollow3D : AcaciaScript3D, ILateUpdate
{
    /// <summary>What to follow. Without one this entity stays where it is.</summary>
    public Transform3D? Target;

    /// <summary>Where this entity goes, from the target, in world space.</summary>
    public Vector3 Offset = new(0.0f, 4.0f, -8.0f);

    /// <summary>
    /// How long this entity lags behind, in seconds: it closes 63% of the way to a target that stands still in this
    /// time. Higher is softer, and 0 keeps it on the target. Not negative.
    /// </summary>
    public float Damping = 0.08f;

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
