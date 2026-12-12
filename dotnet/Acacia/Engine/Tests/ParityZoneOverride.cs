using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Tests;

public enum ParitySampleMode
{
    Off = 0,
    Soft = 2,
}

[ZoneOverride(TypeName = "acacia.tests.ParityOverride", ResolveMode = ZoneResolveMode.Normalized)]
public partial struct ParityZoneOverride
{
    public ParityZoneOverride() { }

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0, 10.0 }, Units = "m")]
    public ZoneValue<float> Distance { get; set; } = ZoneValue<float>.Inherit(2.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Label = "Tint Color")]
    public ZoneValue<Color> Tint { get; set; } = ZoneValue<Color>.Inherit(Color.Black);

    [ZoneField(Blend = ZoneBlend.Step)]
    public ZoneValue<ParitySampleMode> Mode { get; set; } = ZoneValue<ParitySampleMode>.Inherit(ParitySampleMode.Off);

    [ZoneField(Blend = ZoneBlend.Step, AssetType = "acacia.image.texture")]
    public ZoneValue<AssetId> Lut { get; set; } = ZoneValue<AssetId>.Inherit(AssetId.Empty);

    [ZoneField(Blend = ZoneBlend.Step, NameScope = "anchor")]
    public ZoneValue<string> Anchor { get; set; } = ZoneValue<string>.Inherit(string.Empty);
}
