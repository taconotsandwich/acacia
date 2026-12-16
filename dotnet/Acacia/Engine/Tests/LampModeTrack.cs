using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

[AnimationProperty(typeof(PropertyTrackLamp), nameof(PropertyTrackLamp.Mode))]
public sealed partial class LampModeTrack
{
    void ITrackBinder<PropertyTrackLampMode>.Apply(EntityRef entity, PropertyTrackLampMode value) =>
        Apply(PropertyTrackLamps.Placed[entity], value);
}
