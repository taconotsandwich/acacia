using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

[AnimationProperty(typeof(PropertyTrackLamp), nameof(PropertyTrackLamp.Offset))]
public sealed partial class LampOffsetTrack
{
    void ITrackBinder<Vector2>.Apply(EntityRef entity, Vector2 value) =>
        Apply(PropertyTrackLamps.Placed[entity], value);
}
