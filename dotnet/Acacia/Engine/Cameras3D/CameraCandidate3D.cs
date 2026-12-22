using Acacia.Engine.Cameras;

namespace Acacia.Engine.Cameras3D;

/// <summary>
/// A single resolution input: the priority, the tiebreak key, and the VCam's
/// already-evaluated <see cref="CameraState3D"/>. Plain data so the core needs no
/// engine types.
/// </summary>
internal readonly struct CameraCandidate3D
{
    public CameraCandidate3D(int priority, ulong entityIndex, CameraState3D state)
    {
        CinemachineGuards.RequireCandidateEntityIndex(entityIndex, nameof(entityIndex));
        CinemachineGuards.RequireCameraState3D(state, nameof(state));
        Priority = priority;
        EntityIndex = entityIndex;
        State = state;
    }

    /// <summary>Higher wins.</summary>
    public int Priority { get; }

    /// <summary>Lower wins on a priority tie ("created earlier").</summary>
    public ulong EntityIndex { get; }

    /// <summary>The candidate VCam's evaluated camera state.</summary>
    public CameraState3D State { get; }
}
