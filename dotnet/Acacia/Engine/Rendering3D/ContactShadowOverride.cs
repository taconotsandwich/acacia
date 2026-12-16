using Acacia.Engine.Zones;

namespace Acacia.Engine.Rendering3D;

[ZoneOverride(TypeName = "acacia.material.ContactShadows", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct ContactShadowOverride
{
    public ContactShadowOverride() { }

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "world units", Range = new double[] { 0.0, float.MaxValue })]
    public ZoneValue<float> Length { get; set; } = ZoneValue<float>.Inherit(0.5f);

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "world units", Range = new double[] { 0.0, float.MaxValue })]
    public ZoneValue<float> MaxDistance { get; set; } = ZoneValue<float>.Inherit(50.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "world units", Range = new double[] { 0.0, float.MaxValue })]
    public ZoneValue<float> Thickness { get; set; } = ZoneValue<float>.Inherit(0.1f);
}
