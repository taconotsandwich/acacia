using System.Numerics;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Environments;

[ZoneOverride(TypeName = "acacia.environment.Atmosphere", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct AtmosphereOverride
{
    private SettingOverride<bool>? _enabled;

    [ZoneField(Blend = SettingBlend.Step)]
    public SettingOverride<bool> Enabled
    {
        readonly get => _enabled ?? SettingOverride<bool>.Inherit(true);
        set => _enabled = value;
    }

    private SettingOverride<float>? _seaLevel;

    [ZoneField(Blend = SettingBlend.Lerp, Units = "m")]
    public SettingOverride<float> SeaLevel
    {
        readonly get => _seaLevel ?? SettingOverride<float>.Inherit(0.0f);
        set => _seaLevel = value;
    }

    private SettingOverride<float>? _planetRadius;

    [ZoneField(Blend = SettingBlend.Lerp, Units = "km", Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<float> PlanetRadius
    {
        readonly get => _planetRadius ?? SettingOverride<float>.Inherit(6360.0f);
        set => _planetRadius = value;
    }

    private SettingOverride<float>? _thickness;

    [ZoneField(Blend = SettingBlend.Lerp, Units = "km", Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<float> Thickness
    {
        readonly get => _thickness ?? SettingOverride<float>.Inherit(100.0f);
        set => _thickness = value;
    }

    private SettingOverride<Vector3>? _rayleigh;

    [ZoneField(Blend = SettingBlend.Lerp, Units = "1/km", Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<Vector3> Rayleigh
    {
        readonly get => _rayleigh ?? SettingOverride<Vector3>.Inherit(new Vector3(5.802e-3f, 13.558e-3f, 33.1e-3f));
        set => _rayleigh = value;
    }

    private SettingOverride<Vector3>? _mie;

    [ZoneField(Blend = SettingBlend.Lerp, Units = "1/km", Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<Vector3> Mie
    {
        readonly get => _mie ?? SettingOverride<Vector3>.Inherit(new Vector3(3.996e-3f));
        set => _mie = value;
    }

    private SettingOverride<Vector3>? _ozone;

    [ZoneField(Blend = SettingBlend.Lerp, Units = "1/km", Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<Vector3> Ozone
    {
        readonly get => _ozone ?? SettingOverride<Vector3>.Inherit(new Vector3(0.650e-3f, 1.881e-3f, 0.085e-3f));
        set => _ozone = value;
    }

    private SettingOverride<float>? _haze;

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, float.MaxValue })]
    public SettingOverride<float> Haze
    {
        readonly get => _haze ?? SettingOverride<float>.Inherit(1.0f);
        set => _haze = value;
    }

    private SettingOverride<Vector3>? _groundAlbedo;

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, 1.0 })]
    public SettingOverride<Vector3> GroundAlbedo
    {
        readonly get => _groundAlbedo ?? SettingOverride<Vector3>.Inherit(new Vector3(0.3f));
        set => _groundAlbedo = value;
    }
}
