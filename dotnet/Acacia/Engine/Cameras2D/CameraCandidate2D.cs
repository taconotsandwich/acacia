using Acacia.Engine.Cameras;

namespace Acacia.Engine.Cameras2D;

/// <summary>A single 2D resolution input.</summary>
internal readonly struct CameraCandidate2D
{
    public CameraCandidate2D(int priority, ulong entityIndex, CameraState2D state)
    {
        CinemachineGuards.RequireCandidateEntityIndex(entityIndex, nameof(entityIndex));
        CinemachineGuards.RequireCameraState2D(state, nameof(state));
        Priority = priority;
        EntityIndex = entityIndex;
        State = state;
    }

    /// <summary>Higher wins.</summary>
    public int Priority { get; }

    /// <summary>Lower wins on priority ties.</summary>
    public ulong EntityIndex { get; }

    /// <summary>The candidate VCam's evaluated camera state.</summary>
    public CameraState2D State { get; }
}
