using System.Numerics;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Environments;

[ZoneOverride(TypeName = "acacia.environment.Atmosphere", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct AtmosphereOverride
{
    public AtmosphereOverride() { }

    [ZoneField(Blend = SettingBlend.Step)]
    public SettingOverride<bool> Enabled { get; set; } = SettingOverride<bool>.Inherit(true);

    [ZoneField(Blend = SettingBlend.Lerp, Units = "m")]
    public SettingOverride<float> SeaLevel { get; set; } = SettingOverride<float>.Inherit(0.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Units = "km", Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<float> PlanetRadius { get; set; } = SettingOverride<float>.Inherit(6360.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Units = "km", Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<float> Thickness { get; set; } = SettingOverride<float>.Inherit(100.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Units = "1/km", Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<Vector3> Rayleigh { get; set; } =
        SettingOverride<Vector3>.Inherit(new Vector3(5.802e-3f, 13.558e-3f, 33.1e-3f));

    [ZoneField(Blend = SettingBlend.Lerp, Units = "1/km", Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<Vector3> Mie { get; set; } = SettingOverride<Vector3>.Inherit(new Vector3(3.996e-3f));

    [ZoneField(Blend = SettingBlend.Lerp, Units = "1/km", Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<Vector3> Ozone { get; set; } =
        SettingOverride<Vector3>.Inherit(new Vector3(0.650e-3f, 1.881e-3f, 0.085e-3f));

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<float> Haze { get; set; } = SettingOverride<float>.Inherit(1.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, 1.0 })]
    public SettingOverride<Vector3> GroundAlbedo { get; set; } = SettingOverride<Vector3>.Inherit(new Vector3(0.3f));
}
