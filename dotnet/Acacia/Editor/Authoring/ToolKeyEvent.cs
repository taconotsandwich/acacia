using Acacia.Engine;
using Acacia.Engine.Input;

namespace Acacia.Editor.Authoring;

public readonly record struct ToolKeyEvent(Key Key, bool Pressed, ToolModifiers Modifiers);
