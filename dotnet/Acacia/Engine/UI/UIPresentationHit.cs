using System.Numerics;
using Acacia.Engine.Window;

namespace Acacia.Engine.UI;

public readonly record struct UIPresentationHit(ulong Window, UIElementId? Element, Vector2 Position, Vector2 Local)
{
    public bool Hit => Element.HasValue;
}
