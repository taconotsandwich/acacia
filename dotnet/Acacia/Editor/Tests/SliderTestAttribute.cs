using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Tests;

/// <summary>The attribute the slider fixture draws.</summary>
public sealed class SliderTestAttribute(float max) : InspectorAttribute
{
    public float Max { get; } = max;

    public float Step { get; set; }
}
