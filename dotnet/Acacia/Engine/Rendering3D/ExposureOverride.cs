using Acacia.Engine.Zones;

namespace Acacia.Engine.Rendering3D;

[ZoneOverride(TypeName = "acacia.render3d.Exposure", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct ExposureOverride
{
    public ExposureOverride() { }

    [ZoneField(Blend = SettingBlend.Lerp, Units = "EV100")]
    public SettingOverride<float> Ev100 { get; set; } = SettingOverride<float>.Inherit(15.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Units = "stops")]
    public SettingOverride<float> Compensation { get; set; } = SettingOverride<float>.Inherit(0.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Units = "EV100")]
    public SettingOverride<float> MinEv100 { get; set; } = SettingOverride<float>.Inherit(-4.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Units = "EV100")]
    public SettingOverride<float> MaxEv100 { get; set; } = SettingOverride<float>.Inherit(18.0f);
}
