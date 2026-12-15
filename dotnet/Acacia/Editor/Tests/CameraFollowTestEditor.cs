using System.Numerics;
using System.Text.Json.Nodes;
using Acacia.Editor.Inspection;
using Acacia.Engine;
using Acacia.Engine.Cameras2D;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class CameraFollowTestEditor : ComponentEditor<CameraFollow2D>
{
    protected override void OnAdded(InspectorTarget<CameraFollow2D> target) =>
        target.Set(s => s.Offset, target.Get(s => s.Offset) + new Vector2(0, 2));

    protected override ValidationResult Validate(InspectorTarget<CameraFollow2D> target, PropertyPath changed)
    {
        var damping = target.Get(s => s.Damping);
        if (damping < 0)
        {
            return ValidationResult.Refuse("Damping must not be negative.");
        }

        return damping > 100
            ? ValidationResult.Refuse("Damping is capped at 100.", () => target.Set(s => s.Damping, 100f))
            : ValidationResult.Ok;
    }

    protected override void OnChanged(InspectorTarget<CameraFollow2D> target, PropertyPath changed)
    {
        if (changed == target.Path(s => s.Damping) && target.Get(s => s.Damping) == 0)
        {
            target.Set(s => s.Offset, Vector2.Zero);
        }
    }
}
