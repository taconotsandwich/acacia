namespace Acacia.Engine.Timeline;

/// <summary>Convenience conversions between built-in marker ids and typed handles.</summary>
internal static class BuiltinMarkerTypeIdExtensions
{
    /// <summary>Wrap a built-in marker enum value in a strongly typed handle.</summary>
    public static MarkerTypeId AsHandle(this BuiltinMarkerTypeId id) => new((uint)id);
}
