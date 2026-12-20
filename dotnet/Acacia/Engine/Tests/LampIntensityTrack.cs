using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

[AnimationProperty(typeof(PropertyTrackLamp), nameof(PropertyTrackLamp.Intensity))]
public sealed partial class LampIntensityTrack
{
    void ITrackBinder<float>.Apply(Entity entity, float value) => Apply(PropertyTrackLamps.Placed[entity], value);

    bool ITrackBinder<float>.TryRead(Entity entity, out float value)
    {
        bool found = PropertyTrackLamps.Placed.TryGetValue(entity, out var lamp);
        value = lamp?.Intensity ?? 0f;
        return found;
    }
}
