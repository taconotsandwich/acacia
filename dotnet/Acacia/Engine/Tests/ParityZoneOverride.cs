using Acacia.Engine.Mathematics;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Tests;

[ZoneOverride(TypeName = "acacia.tests.ParityOverride", ResolveMode = ZoneResolveMode.Normalized)]
public partial struct ParityZoneOverride
{
    public ParityZoneOverride() { }

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, 10.0 }, Units = "m")]
    public SettingOverride<float> Distance { get; set; } = SettingOverride<float>.Inherit(2.0f);

    [ZoneField(Blend = SettingBlend.Lerp, Label = "Tint Color")]
    public SettingOverride<Color> Tint { get; set; } = SettingOverride<Color>.Inherit(Color.Black);

    [ZoneField(Blend = SettingBlend.Step)]
    public SettingOverride<ParitySampleMode> Mode { get; set; } =
        SettingOverride<ParitySampleMode>.Inherit(ParitySampleMode.Off);

    [ZoneField(Blend = SettingBlend.Step, AssetType = "acacia.image.texture")]
    public SettingOverride<AssetId> Lut { get; set; } = SettingOverride<AssetId>.Inherit(AssetId.Empty);

    [ZoneField(Blend = SettingBlend.Step, NameScope = "anchor")]
    public SettingOverride<string> Anchor { get; set; } = SettingOverride<string>.Inherit(string.Empty);
}
