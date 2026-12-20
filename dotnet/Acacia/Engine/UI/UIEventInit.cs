using System.Numerics;

namespace Acacia.Engine.UI;

internal readonly record struct UIEventInit(
    string EventType,
    UIElementId Target,
    UIElementId CurrentTarget,
    UIDispatchPhase DispatchPhase,
    bool Bubbles,
    bool Cancelable,
    bool Composed,
    bool IsTrusted,
    ulong Frame,
    ulong Sequence,
    ulong Window,
    UIActionModifiers Modifiers,
    string AuthoredId,
    UIElementId? CollectionView,
    UICollectionKey? CollectionKey,
    uint Subject,
    Vector2? ScrollDelta = null
);
