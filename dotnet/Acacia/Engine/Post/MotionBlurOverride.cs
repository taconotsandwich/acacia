using Acacia.Engine.Zones;

namespace Acacia.Engine.Post;

[ZoneOverride(TypeName = "acacia.post.MotionBlur", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct MotionBlurOverride
{
    public MotionBlurOverride() { }

    [ZoneField(Blend = ZoneBlend.Step)]
    public ZoneValue<bool> Enabled { get; set; } = ZoneValue<bool>.Inherit(false);

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0, 1.0 })]
    public ZoneValue<float> Amount { get; set; } = ZoneValue<float>.Inherit(0.5f);

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0, float.MaxValue })]
    public ZoneValue<float> MaxBlurRadius { get; set; } = ZoneValue<float>.Inherit(0.05f);
}
