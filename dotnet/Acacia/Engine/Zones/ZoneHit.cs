#nullable enable

namespace Acacia.Engine.Zones;

/// <summary>
/// One zone that covers a query's point, whatever override types its profile
/// holds: the zone's entity, its profile, its priority, whether it is global,
/// and the factor it applies with there, its weight times its falloff.
/// </summary>
public readonly record struct ZoneHit(
    Entity Entity,
    AssetRef<ZoneProfileAsset> Profile,
    int Priority,
    bool IsGlobal,
    float Factor
)
{
    internal static ZoneHit FromFfi(in FfiZoneHit hit)
    {
        Guid profile = hit.ProfileId.ToGuid();
        return new ZoneHit(
            hit.Entity,
            profile == Guid.Empty ? AssetRef<ZoneProfileAsset>.Empty : AssetRef<ZoneProfileAsset>.From(profile),
            hit.Priority,
            hit.IsGlobal != 0,
            hit.Factor
        );
    }
}
