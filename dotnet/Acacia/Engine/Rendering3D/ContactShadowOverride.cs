#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>Contact-ray zone values in metres. Null leaves a renderer parameter unchanged.</summary>
public readonly record struct ContactShadowOverride(
    float? Length = null,
    float? MaxDistance = null,
    float? Thickness = null)
{
    private const string OverrideType = "acacia.material.ContactShadows";

    /// <summary>
    /// Encode a baked ZoneProfile payload for Assets.Reload. When an existing
    /// payload is supplied, preserve every other override in that profile.
    /// </summary>
    public byte[] EncodeProfile(ReadOnlySpan<byte> existingProfile = default)
    {
        var parameters = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["length"] = ZoneProfileEncoding.Parameter(Length, 0.5f, nameof(Length)),
            ["max_distance"] = ZoneProfileEncoding.Parameter(MaxDistance, 50.0f, nameof(MaxDistance)),
            ["thickness"] = ZoneProfileEncoding.Parameter(Thickness, 0.1f, nameof(Thickness)),
        };
        return ZoneProfileEncoding.Encode(OverrideType, parameters, existingProfile);
    }
}
