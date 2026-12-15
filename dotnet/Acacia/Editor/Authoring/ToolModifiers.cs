using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Authoring;

[Flags]
public enum ToolModifiers
{
    None = 0,
    Shift = 1,
    Control = 2,
    Alt = 4,
    Meta = 8,
}
