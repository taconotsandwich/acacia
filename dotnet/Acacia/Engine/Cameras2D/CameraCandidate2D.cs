using Acacia.Engine.Cameras;

namespace Acacia.Engine.Cameras2D;

/// <summary>A single 2D resolution input.</summary>
internal readonly struct CameraCandidate2D
{
    public CameraCandidate2D(int priority, Entity camera, CameraState2D state)
    {
        CinemachineGuards.RequireCandidateCamera(camera, nameof(camera));
        CinemachineGuards.RequireCameraState2D(state, nameof(state));
        Priority = priority;
        Camera = camera;
        State = state;
    }

    /// <summary>Higher wins.</summary>
    public int Priority { get; }

    /// <summary>The virtual camera's entity; lower entity bits win on a priority tie.</summary>
    public Entity Camera { get; }

    /// <summary>The candidate VCam's evaluated camera state.</summary>
    public CameraState2D State { get; }
}
