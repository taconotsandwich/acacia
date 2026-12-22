using Acacia.Engine.Zones;

namespace Acacia.Engine.Environments;

[ZoneOverride(TypeName = "acacia.environment.VolumetricClouds", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct VolumetricCloudsOverride
{
    public VolumetricCloudsOverride() { }

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, 1.0 })]
    public SettingOverride<float> Coverage { get; set; } = SettingOverride<float>.Inherit(0.5f);
}
