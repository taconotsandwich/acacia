#nullable enable
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering3D;

/// <summary>Contact-ray zone values in metres. Null leaves a renderer parameter unchanged.</summary>
public readonly record struct ContactShadowOverride(
    float? Length = null,
    float? MaxDistance = null,
    float? Thickness = null)
{
    private const string ProfileType = "acacia.zone.zoneprofile";
    private const string OverrideType = "acacia.material.ContactShadows";

    /// <summary>
    /// Encode a baked ZoneProfile payload for Assets.Reload. When an existing
    /// payload is supplied, preserve every other override in that profile.
    /// </summary>
    public byte[] EncodeProfile(ReadOnlySpan<byte> existingProfile = default)
    {
        var parameters = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["length"] = Parameter(Length, 0.5f, nameof(Length)),
            ["max_distance"] = Parameter(MaxDistance, 50.0f, nameof(MaxDistance)),
            ["thickness"] = Parameter(Thickness, 0.1f, nameof(Thickness)),
        };
        var document = existingProfile.IsEmpty
            ? new Dictionary<string, object>(StringComparer.Ordinal) { ["type"] = ProfileType }
            : BinaryValueReader.DecodeTable(existingProfile);
        if (!document.TryGetValue("type", out object? type) || type is not string name || name != ProfileType)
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
        overrides[OverrideType] = parameters;
        return BinaryValueWriter.EncodeTable(document);
    }

    private static Dictionary<string, object> Parameter(float? value, float fallback, string name)
    {
        if (value.HasValue)
            RuntimeReferenceGuards.RequireNonNegative(value.Value, name);
        return new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["overrides"] = value.HasValue,
            ["value"] = value ?? fallback,
        };
    }
}
