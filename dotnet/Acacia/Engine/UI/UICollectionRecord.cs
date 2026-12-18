using Acacia.Engine.Input;

namespace Acacia.Engine.UI;

public sealed record UICollectionRecord(
    UICollectionKey Key,
    IReadOnlyList<UICollectionField> Fields,
    UICollectionKey? Parent = null
);
