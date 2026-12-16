using System.Numerics;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Environments;

[ZoneOverride(TypeName = "acacia.environment.Atmosphere", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct AtmosphereOverride
{
    public AtmosphereOverride() { }

    [ZoneField(Blend = ZoneBlend.Step)]
    public ZoneValue<bool> Enabled { get; set; } = ZoneValue<bool>.Inherit(true);

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "m")]
    public ZoneValue<float> SeaLevel { get; set; } = ZoneValue<float>.Inherit(0.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "km", Range = new double[] { 0.0, float.MaxValue })]
    public ZoneValue<float> PlanetRadius { get; set; } = ZoneValue<float>.Inherit(6360.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "km", Range = new double[] { 0.0, float.MaxValue })]
    public ZoneValue<float> Thickness { get; set; } = ZoneValue<float>.Inherit(100.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "1/km", Range = new double[] { 0.0, float.MaxValue })]
    public ZoneValue<Vector3> Rayleigh { get; set; } =
        ZoneValue<Vector3>.Inherit(new Vector3(5.802e-3f, 13.558e-3f, 33.1e-3f));

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "1/km", Range = new double[] { 0.0, float.MaxValue })]
    public ZoneValue<Vector3> Mie { get; set; } = ZoneValue<Vector3>.Inherit(new Vector3(3.996e-3f));

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "1/km", Range = new double[] { 0.0, float.MaxValue })]
    public ZoneValue<Vector3> Ozone { get; set; } =
        ZoneValue<Vector3>.Inherit(new Vector3(0.650e-3f, 1.881e-3f, 0.085e-3f));

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0, float.MaxValue })]
    public ZoneValue<float> Haze { get; set; } = ZoneValue<float>.Inherit(1.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0, 1.0 })]
    public ZoneValue<Vector3> GroundAlbedo { get; set; } = ZoneValue<Vector3>.Inherit(new Vector3(0.3f));
}
