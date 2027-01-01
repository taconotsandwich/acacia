using Acacia.Engine;

namespace Acacia.Editor.World;

/// <summary>
/// Which pose a moved node keeps, and its index among the new parent's children. <c>default</c> keeps the
/// world pose and puts the node last.
/// </summary>
public readonly record struct ReparentOptions
{
    private readonly bool _keepLocalPose;

    public ReparentOptions(ReparentMode mode, int? siblingIndex = null)
    {
        Mode = mode;
        SiblingIndex = siblingIndex;
    }

    /// <exception cref="ArgumentOutOfRangeException">The mode is not one of the enum's members.</exception>
    public ReparentMode Mode
    {
        get => _keepLocalPose ? ReparentMode.KeepLocalPose : ReparentMode.KeepWorldPose;
        init =>
            _keepLocalPose = value switch
            {
                ReparentMode.KeepLocalPose => true,
                ReparentMode.KeepWorldPose => false,
                _ => throw new ArgumentOutOfRangeException(nameof(value), value, "unknown reparent mode"),
            };
    }

    /// <summary>The node's index among its new siblings, or null to put it last.</summary>
    public int? SiblingIndex { get; init; }
}
