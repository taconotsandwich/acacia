using Acacia.Engine.Cameras;
using Acacia.Engine.Curves;

namespace Acacia.Engine.Cameras2D;

/// <summary>
/// A pure, engine-free two-slot blend interpolator driving a single
/// <see cref="CameraState2D"/> output.
/// </summary>
internal sealed class CameraBlend2D
{
    private readonly CameraBlendCore<CameraState2D> _core = new(
        CameraState2D.Default,
        CinemachineGuards.RequireCameraState2D,
        StatesEqual,
        CameraState2D.Lerp
    );

    internal CameraBlendCore<CameraState2D> Core => _core;

    /// <summary>The state the brain should currently apply to the real 2D camera.</summary>
    public CameraState2D Output => _core.Output;

    /// <summary>True while an active blend is in progress.</summary>
    public bool IsBlending => _core.IsBlending;

    /// <summary>Normalized blend progress in [0, 1]. Returns 1 when idle.</summary>
    public float Progress => _core.Progress;

    /// <summary>The state the machine is currently driving toward.</summary>
    public CameraState2D Target => _core.Target;

    /// <summary>Force the machine to a settled state with no active blend.</summary>
    public void Snap(in CameraState2D state) => _core.Snap(in state);

    /// <summary>
    /// Set the desired target state. Interrupting an active blend snapshots the
    /// current output as the new origin, preserving visual continuity.
    /// </summary>
    public void SetTarget(in CameraState2D target, float duration, Ease ease) =>
        _core.SetTarget(in target, duration, ease);

    /// <summary>
    /// Update the destination of the current live VCam without restarting the blend.
    /// Used when the same VCam stays live but its pose moves frame-to-frame so a
    /// continuously-moving live VCam settles instead of restarting every frame.
    /// </summary>
    public void Retarget(in CameraState2D target) => _core.Retarget(in target);

    /// <summary>Advance the active blend by <paramref name="dt"/>.</summary>
    public CameraState2D Advance(float dt) => _core.Advance(dt);

    private static bool StatesEqual(in CameraState2D a, in CameraState2D b) =>
        a.Position == b.Position
        && a.Rotation == b.Rotation
        && a.Zoom == b.Zoom
        && a.BackgroundColor == b.BackgroundColor;
}
