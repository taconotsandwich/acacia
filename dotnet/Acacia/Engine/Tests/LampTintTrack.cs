using Acacia.Engine.CompilerServices;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

[AnimationProperty(typeof(PropertyTrackLamp), nameof(PropertyTrackLamp.Tint))]
public sealed partial class LampTintTrack
{
    void ITrackBinder<Color>.Apply(EntityRef entity, Color value) => Apply(PropertyTrackLamps.Placed[entity], value);
}
