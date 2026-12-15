using Acacia.Engine.Zones;

namespace Acacia.Engine.Environment;

[ZoneOverride(TypeName = "acacia.environment.VolumetricClouds", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct CloudCoverageOverride
{
    public CloudCoverageOverride() { }

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0, 1.0 })]
    public ZoneValue<float> Coverage { get; set; } = ZoneValue<float>.Inherit(0.5f);
}
