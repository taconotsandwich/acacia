using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

[AnimationProperty(typeof(PropertyTrackLamp), nameof(PropertyTrackLamp.Lit))]
public sealed partial class LampLitTrack
{
    void ITrackBinder<bool>.Apply(Entity entity, bool value) => Apply(PropertyTrackLamps.Placed[entity], value);
}
