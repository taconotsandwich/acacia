using Acacia.Engine;
using Acacia.Engine.Input;
using Acacia.Engine.UI;

namespace Acacia.Editor.Authoring;

public readonly record struct ToolKeyEvent(Key Key, bool Pressed, UIActionModifiers Modifiers);
