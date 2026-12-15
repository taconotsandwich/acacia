using Acacia.Engine;

namespace Acacia.Editor.Authoring;

public readonly record struct ToolKeyEvent(Key Key, bool Pressed, ToolModifiers Modifiers);
