using Acacia.Engine.Zones;

namespace Acacia.Engine.Post;

[ZoneOverride(TypeName = "acacia.post.Bloom", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct BloomOverride
{
    public BloomOverride() { }

    [ZoneField(Blend = SettingBlend.Step)]
    public SettingOverride<bool> Enabled { get; set; } = SettingOverride<bool>.Inherit(true);

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<float> Threshold { get; set; } = SettingOverride<float>.Inherit(1.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<float> Intensity { get; set; } = SettingOverride<float>.Inherit(0.8f);

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, 1.0 })]
    public SettingOverride<float> Scatter { get; set; } = SettingOverride<float>.Inherit(0.7f);
}
