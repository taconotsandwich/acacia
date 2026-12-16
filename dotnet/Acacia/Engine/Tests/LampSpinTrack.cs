using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

[AnimationProperty(typeof(PropertyTrackLamp), nameof(PropertyTrackLamp.Spin))]
public sealed partial class LampSpinTrack
{
    void ITrackBinder<Quaternion>.Apply(EntityRef entity, Quaternion value) =>
        Apply(PropertyTrackLamps.Placed[entity], value);
}
