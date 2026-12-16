using Acacia.Engine.Zones;

namespace Acacia.Engine.Rendering3D;

[ZoneOverride(TypeName = "acacia.render3d.Exposure", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct ExposureOverride
{
    public ExposureOverride() { }

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "EV100")]
    public ZoneValue<float> Ev100 { get; set; } = ZoneValue<float>.Inherit(15.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "stops")]
    public ZoneValue<float> Compensation { get; set; } = ZoneValue<float>.Inherit(0.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "EV100")]
    public ZoneValue<float> MinEv100 { get; set; } = ZoneValue<float>.Inherit(-4.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "EV100")]
    public ZoneValue<float> MaxEv100 { get; set; } = ZoneValue<float>.Inherit(18.0f);
}
