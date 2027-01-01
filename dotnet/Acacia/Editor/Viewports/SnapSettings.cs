namespace Acacia.Editor.Viewports;

/// <summary>
/// The steps a viewport drag snaps to. A step left unset is the one a new editor starts with, so
/// <c>default</c> is usable: <see cref="MoveStep"/> 1, <see cref="RotateStepRadians"/> 15 degrees and
/// <see cref="ScaleStep"/> 0.1, with snapping off.
/// </summary>
public readonly record struct SnapSettings
{
    private readonly float? _moveStep;
    private readonly float? _rotateStepRadians;
    private readonly float? _scaleStep;

    public SnapSettings(bool enabled, float moveStep, float rotateStepRadians, float scaleStep)
    {
        Enabled = enabled;
        MoveStep = moveStep;
        RotateStepRadians = rotateStepRadians;
        ScaleStep = scaleStep;
    }

    public bool Enabled { get; init; }

    /// <summary>World units between two positions.</summary>
    public float MoveStep
    {
        get => _moveStep ?? 1f;
        init => _moveStep = value;
    }

    /// <summary>Radians between two rotations.</summary>
    public float RotateStepRadians
    {
        get => _rotateStepRadians ?? float.DegreesToRadians(15f);
        init => _rotateStepRadians = value;
    }

    /// <summary>The factor between two scales.</summary>
    public float ScaleStep
    {
        get => _scaleStep ?? 0.1f;
        init => _scaleStep = value;
    }

    public bool Equals(SnapSettings other) =>
        Enabled == other.Enabled
        && MoveStep.Equals(other.MoveStep)
        && RotateStepRadians.Equals(other.RotateStepRadians)
        && ScaleStep.Equals(other.ScaleStep);

    public override int GetHashCode() => HashCode.Combine(Enabled, MoveStep, RotateStepRadians, ScaleStep);
}
