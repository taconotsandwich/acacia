using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

[AnimationProperty(typeof(PropertyTrackLamp), nameof(PropertyTrackLamp.Channels))]
public sealed partial class LampChannelsTrack
{
    void ITrackBinder<Vector4>.Apply(EntityRef entity, Vector4 value) =>
        Apply(PropertyTrackLamps.Placed[entity], value);
}
