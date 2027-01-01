using System.Numerics;
using Acacia.Engine.Window;

namespace Acacia.Engine.UI;

internal readonly record struct UIEventInit(
    string EventType,
    Element Target,
    Element CurrentTarget,
    UIDispatchPhase DispatchPhase,
    bool Bubbles,
    bool Cancelable,
    bool Composed,
    bool IsTrusted,
    ulong Frame,
    ulong Sequence,
    WindowId Window,
    UIActionModifiers Modifiers,
    string AuthoredId,
    Element? CollectionView,
    UICollectionKey? CollectionKey,
    uint Subject,
    Vector2? ScrollDelta = null
);
