using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

[AnimationProperty(typeof(PropertyTrackLamp), nameof(PropertyTrackLamp.Drift))]
public sealed partial class LampDriftTrack
{
    void ITrackBinder<Vector3>.Apply(EntityRef entity, Vector3 value) =>
        Apply(PropertyTrackLamps.Placed[entity], value);
}
