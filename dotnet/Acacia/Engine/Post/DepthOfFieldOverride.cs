using Acacia.Engine.Zones;

namespace Acacia.Engine.Post;

[ZoneOverride(TypeName = "acacia.post.DepthOfField", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct DepthOfFieldOverride
{
    public DepthOfFieldOverride() { }

    [ZoneField(Blend = ZoneBlend.Step)]
    public ZoneValue<bool> Enabled { get; set; } = ZoneValue<bool>.Inherit(false);

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0, float.MaxValue })]
    public ZoneValue<float> MaxBlurRadius { get; set; } = ZoneValue<float>.Inherit(0.015f);
}
