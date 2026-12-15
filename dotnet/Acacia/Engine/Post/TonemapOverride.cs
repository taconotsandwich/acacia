using Acacia.Engine.Zones;

namespace Acacia.Engine.Post;

[ZoneOverride(TypeName = "acacia.post.Tonemap", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct TonemapOverride
{
    public TonemapOverride() { }

    [ZoneField(Blend = ZoneBlend.Lerp)]
    public ZoneValue<float> Contrast { get; set; } = ZoneValue<float>.Inherit(1.0f);
}
