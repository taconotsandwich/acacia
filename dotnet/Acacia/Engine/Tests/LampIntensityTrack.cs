using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

[AnimationProperty(typeof(PropertyTrackLamp), nameof(PropertyTrackLamp.Intensity))]
public sealed partial class LampIntensityTrack
{
    void ITrackBinder<float>.Apply(EntityRef entity, float value) => Apply(PropertyTrackLamps.Placed[entity], value);

    bool ITrackBinder<float>.TryRead(EntityRef entity, out float value)
    {
        bool found = PropertyTrackLamps.Placed.TryGetValue(entity, out var lamp);
        value = lamp?.Intensity ?? 0f;
        return found;
    }
}
