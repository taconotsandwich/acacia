#nullable enable
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering3D;

internal static class ZoneProfileEncoding
{
    private const string ProfileType = "acacia.zone.zoneprofile";

    internal static byte[] Encode(string type, Dictionary<string, object> parameters, ReadOnlySpan<byte> existingProfile)
    {
        var document = existingProfile.IsEmpty
            ? new Dictionary<string, object>(StringComparer.Ordinal) { ["type"] = ProfileType }
            : BinaryValueReader.DecodeTable(existingProfile);
        if (!document.TryGetValue("type", out object? value) || value is not string name || name != ProfileType)
            throw new ArgumentException("Expected a ZoneProfile payload.", nameof(existingProfile));
        Dictionary<string, object> overrides;
        if (document.TryGetValue("overrides", out object? current))
        {
            overrides = current as Dictionary<string, object>
                ?? throw new ArgumentException("ZoneProfile overrides must be a table.", nameof(existingProfile));
        }
        else
        {
            overrides = new Dictionary<string, object>(StringComparer.Ordinal);
            document["overrides"] = overrides;
        }
        overrides[type] = parameters;
        return BinaryValueWriter.EncodeTable(document);
    }

    internal static Dictionary<string, object> Parameter(float? value, float fallback, string name)
    {
        if (value.HasValue)
            RuntimeReferenceGuards.RequireNonNegative(value.Value, name);
        return new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["overrides"] = value.HasValue,
            ["value"] = value ?? fallback,
        };
    }

    internal static Dictionary<string, object> Parameter(bool? value) => new(StringComparer.Ordinal)
    {
        ["overrides"] = value.HasValue,
        ["value"] = value ?? false,
    };
}
