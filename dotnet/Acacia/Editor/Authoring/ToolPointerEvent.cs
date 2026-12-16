using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Authoring;

public readonly record struct ToolPointerEvent(
    ToolPointerPhase Phase,
    ToolPointerButton Button,
    ToolModifiers Modifiers,
    Vector2 Position,
    Ray Ray,
    Matrix4x4 ViewProjection,
    Vector2 ViewSize
);
