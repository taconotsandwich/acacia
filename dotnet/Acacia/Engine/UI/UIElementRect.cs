using System.Numerics;
using Acacia.Engine.Window;

namespace Acacia.Engine.UI;

public readonly record struct UIElementRect(ulong Window, Vector2 Position, Vector2 Size);
