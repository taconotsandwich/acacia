using Acacia.Engine.Zones;

namespace Acacia.Engine.Post;

[ZoneOverride(TypeName = "acacia.post.DepthOfField", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct DepthOfFieldOverride
{
    public DepthOfFieldOverride() { }

    [ZoneField(Blend = SettingBlend.Step)]
    public SettingOverride<bool> Enabled { get; set; } = SettingOverride<bool>.Inherit(false);

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<float> MaxBlurRadius { get; set; } = SettingOverride<float>.Inherit(0.015f);
}
