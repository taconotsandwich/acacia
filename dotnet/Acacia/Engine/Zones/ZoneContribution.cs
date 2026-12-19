#nullable enable

namespace Acacia.Engine.Zones;

public sealed record ZoneContribution<T>(
    Entity Source,
    AssetRef<ZoneProfileAsset> Profile,
    int Priority,
    bool IsGlobal,
    float Factor,
    double ResolvedWeight,
    T Value
);
