using Acacia.Engine.Zones;

namespace Acacia.Engine.Post;

[ZoneOverride(TypeName = "acacia.post.ColorGrading", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct ColorGradingOverride
{
    public ColorGradingOverride() { }

    [ZoneField(Blend = ZoneBlend.Step)]
    public ZoneValue<bool> Enabled { get; set; } = ZoneValue<bool>.Inherit(true);

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "stops", Range = new double[] { -10.0, 10.0 })]
    public ZoneValue<float> PostExposure { get; set; } = ZoneValue<float>.Inherit(0.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0, 4.0 })]
    public ZoneValue<float> Contrast { get; set; } = ZoneValue<float>.Inherit(1.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0, 4.0 })]
    public ZoneValue<float> Saturation { get; set; } = ZoneValue<float>.Inherit(1.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { -1.0, 1.0 })]
    public ZoneValue<float> Temperature { get; set; } = ZoneValue<float>.Inherit(0.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { -1.0, 1.0 })]
    public ZoneValue<float> Tint { get; set; } = ZoneValue<float>.Inherit(0.0f);
}
