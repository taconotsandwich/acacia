using Acacia.Engine.Cameras;

namespace Acacia.Engine.Cameras3D;

/// <summary>
/// A single resolution input: the priority, the virtual camera's entity as the
/// tiebreak key, and the VCam's already-evaluated <see cref="CameraState3D"/>.
/// </summary>
internal readonly struct CameraCandidate3D
{
    public CameraCandidate3D(int priority, Entity camera, CameraState3D state)
    {
        CinemachineGuards.RequireCandidateCamera(camera, nameof(camera));
        CinemachineGuards.RequireCameraState3D(state, nameof(state));
        Priority = priority;
        Camera = camera;
        State = state;
    }

    /// <summary>Higher wins.</summary>
    public int Priority { get; }

    /// <summary>The virtual camera's entity; lower entity bits win on a priority tie.</summary>
    public Entity Camera { get; }

    /// <summary>The candidate VCam's evaluated camera state.</summary>
    public CameraState3D State { get; }
}
