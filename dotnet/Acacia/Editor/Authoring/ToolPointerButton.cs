using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Authoring;

/// <summary>
/// A pointer event in the world viewport: the position in the viewport panel
/// and the world ray under it.
/// </summary>
public enum ToolPointerButton
{
    None,
    Primary,
    Secondary,
    Middle,
}
