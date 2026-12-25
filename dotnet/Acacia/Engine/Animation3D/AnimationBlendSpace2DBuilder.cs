#nullable enable
using System.Numerics;
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal sealed class AnimationBlendSpace2DBuilder
{
    private readonly AnimationGraph3D _graph;
    private readonly AnimationFloat _x;
    private readonly AnimationFloat _y;
    private readonly List<AnimationBlendSpace2DEntry> _entries = new();
    private AnimationPose? _built;

    internal AnimationBlendSpace2DBuilder(AnimationGraph3D graph, AnimationFloat x, AnimationFloat y)
    {
        _graph = graph;
        _x = x;
        _y = y;
    }

    public AnimationBlendSpace2DBuilder Entry(Vector2 position, AnimationClipSource clip)
    {
        EnsureNotBuilt();
        AnimationGuards.RequireFinite(position, nameof(position));
        clip.Validate(nameof(clip));
        _entries.Add(new AnimationBlendSpace2DEntry(position, clip));
        return this;
    }

    public AnimationPose Build() => _built ??= _graph.AddBlendSpace2D(_x, _y, _entries);

    public static implicit operator AnimationPose(AnimationBlendSpace2DBuilder builder) => builder.Build();

    private void EnsureNotBuilt()
    {
        if (_built.HasValue)
            throw new InvalidOperationException("BlendSpace2D has already been built.");
    }
}
