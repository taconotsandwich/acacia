namespace Acacia.Engine;

/// <summary>
/// The overrides a <see cref="Zone2D"/> or <see cref="Zone3D"/> applies: one
/// typed override per engine system that consumes zones, each parameter
/// marked as overridden or left to the system's own settings.
/// </summary>
/// <remarks>
/// A zone profile is a data asset that the native runtime loads and
/// evaluates. This managed type is the typed <see cref="AssetRef{T}"/> target
/// for profile references.
/// </remarks>
[AssetCatalogType("acacia.zone.zoneprofile")]
public sealed class ZoneProfile : Asset
{
}
