using Acacia.Engine.Zones;

namespace Acacia.Engine.Post;

[ZoneOverride(TypeName = "acacia.post.Tonemap", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct TonemapOverride
{
    public TonemapOverride() { }

    [ZoneField(Blend = SettingBlend.Lerp)]
    public SettingOverride<float> Contrast { get; set; } = SettingOverride<float>.Inherit(1.0f);
}
