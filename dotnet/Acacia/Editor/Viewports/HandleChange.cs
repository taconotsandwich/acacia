using Acacia.Editor.Authoring;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Viewports;

/// <summary>Lifecycle phase of an interactive editor handle manipulation.</summary>
public enum HandleChange
{
    None,
    Started,
    Changed,
    Ended,
}
