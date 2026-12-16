using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

[AnimationProperty(typeof(PropertyTrackLamp), nameof(PropertyTrackLamp.Glow))]
public sealed partial class LampGlowTrack
{
    void ITrackBinder<AssetRef<PropertyTrackGlow>>.Apply(EntityRef entity, AssetRef<PropertyTrackGlow> value) =>
        Apply(PropertyTrackLamps.Placed[entity], value);
}
