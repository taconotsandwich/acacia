using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Authoring;

public enum ToolPointerPhase
{
    Down,

    /// <summary>A move while the tool does not hold the pointer.</summary>
    Move,

    /// <summary>A move while the tool holds the pointer.</summary>
    Drag,

    Up,
}
