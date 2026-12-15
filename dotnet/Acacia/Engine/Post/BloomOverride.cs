using Acacia.Engine.Zones;

namespace Acacia.Engine.Post;

[ZoneOverride(TypeName = "acacia.post.Bloom", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct BloomOverride
{
    public BloomOverride() { }

    [ZoneField(Blend = ZoneBlend.Step)]
    public ZoneValue<bool> Enabled { get; set; } = ZoneValue<bool>.Inherit(true);

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0, float.MaxValue })]
    public ZoneValue<float> Threshold { get; set; } = ZoneValue<float>.Inherit(1.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0, float.MaxValue })]
    public ZoneValue<float> Intensity { get; set; } = ZoneValue<float>.Inherit(0.8f);

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0, 1.0 })]
    public ZoneValue<float> Scatter { get; set; } = ZoneValue<float>.Inherit(0.7f);
}
