using Acacia.Engine.Zones;

namespace Acacia.Engine.Post;

[ZoneOverride(TypeName = "acacia.post.ColorGrading", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct ColorGradingOverride
{
    public ColorGradingOverride() { }

    [ZoneField(Blend = SettingBlend.Step)]
    public SettingOverride<bool> Enabled { get; set; } = SettingOverride<bool>.Inherit(true);

    [ZoneField(Blend = SettingBlend.Lerp, Units = "stops", Range = new double[] { -10.0, 10.0 })]
    public SettingOverride<float> PostExposure { get; set; } = SettingOverride<float>.Inherit(0.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, 4.0 })]
    public SettingOverride<float> Contrast { get; set; } = SettingOverride<float>.Inherit(1.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, 4.0 })]
    public SettingOverride<float> Saturation { get; set; } = SettingOverride<float>.Inherit(1.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { -1.0, 1.0 })]
    public SettingOverride<float> Temperature { get; set; } = SettingOverride<float>.Inherit(0.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { -1.0, 1.0 })]
    public SettingOverride<float> Tint { get; set; } = SettingOverride<float>.Inherit(0.0f);
}
