#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>Depth-of-field zone settings. Null inherits the camera or renderer value.</summary>
public readonly record struct DepthOfFieldOverride(bool? Enabled = null, float? MaxBlurRadius = null)
{
    /// <summary>Encode a ZoneProfile, preserving its other effect overrides.</summary>
    public byte[] EncodeProfile(ReadOnlySpan<byte> existingProfile = default) =>
        ZoneProfileEncoding.Encode("acacia.post.DepthOfField", new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["enabled"] = ZoneProfileEncoding.Parameter(Enabled),
            ["max_blur_radius"] = ZoneProfileEncoding.Parameter(MaxBlurRadius, 0.015f, nameof(MaxBlurRadius)),
        }, existingProfile);
}

/// <summary>Motion-blur zone settings. Radius is capped by the renderer; amount is independent of shutter.</summary>
public readonly record struct MotionBlurOverride(bool? Enabled = null, float? Amount = null, float? MaxBlurRadius = null)
{
    /// <summary>Encode a ZoneProfile, preserving its other effect overrides.</summary>
    public byte[] EncodeProfile(ReadOnlySpan<byte> existingProfile = default)
    {
        if (Amount > 1.0f)
            throw new ArgumentOutOfRangeException(nameof(Amount), Amount, "Motion-blur amount must be between zero and one.");
        return ZoneProfileEncoding.Encode("acacia.post.MotionBlur", new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["enabled"] = ZoneProfileEncoding.Parameter(Enabled),
            ["amount"] = ZoneProfileEncoding.Parameter(Amount, 0.5f, nameof(Amount)),
            ["max_blur_radius"] = ZoneProfileEncoding.Parameter(MaxBlurRadius, 0.05f, nameof(MaxBlurRadius)),
        }, existingProfile);
    }
}
