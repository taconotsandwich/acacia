using Acacia.Engine.Zones;

namespace Acacia.Engine.Post;

[ZoneOverride(TypeName = "acacia.post.MotionBlur", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct MotionBlurOverride
{
    public MotionBlurOverride() { }

    [ZoneField(Blend = SettingBlend.Step)]
    public SettingOverride<bool> Enabled { get; set; } = SettingOverride<bool>.Inherit(false);

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, 1.0 })]
    public SettingOverride<float> Amount { get; set; } = SettingOverride<float>.Inherit(0.5f);

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<float> MaxBlurRadius { get; set; } = SettingOverride<float>.Inherit(0.05f);
}
