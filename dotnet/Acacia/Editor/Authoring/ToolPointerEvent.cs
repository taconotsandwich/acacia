using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.UI;

namespace Acacia.Editor.Authoring;

public readonly record struct ToolPointerEvent(
    ToolPointerPhase Phase,
    ToolPointerButton Button,
    UIActionModifiers Modifiers,
    Vector2 Position,
    Ray Ray,
    Matrix4x4 ViewProjection,
    Vector2 ViewSize
);
