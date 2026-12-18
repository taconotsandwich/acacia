using Acacia.Engine.Zones;

namespace Acacia.Engine.Rendering3D;

[ZoneOverride(TypeName = "acacia.material.ContactShadow", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct ContactShadowOverride
{
    public ContactShadowOverride() { }

    [ZoneField(Blend = SettingBlend.Lerp, Units = "world units", Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<float> Length { get; set; } = SettingOverride<float>.Inherit(0.5f);

    [ZoneField(Blend = SettingBlend.Lerp, Units = "world units", Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<float> MaxDistance { get; set; } = SettingOverride<float>.Inherit(50.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Units = "world units", Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<float> Thickness { get; set; } = SettingOverride<float>.Inherit(0.1f);
}
