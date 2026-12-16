using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

[AnimationProperty(typeof(PropertyTrackLamp), nameof(PropertyTrackLamp.Level))]
public sealed partial class LampLevelTrack
{
    void ITrackBinder<int>.Apply(EntityRef entity, int value) => Apply(PropertyTrackLamps.Placed[entity], value);
}
