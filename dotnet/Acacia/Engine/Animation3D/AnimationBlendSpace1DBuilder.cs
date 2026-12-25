#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal sealed class AnimationBlendSpace1DBuilder
{
    private readonly AnimationGraph3D _graph;
    private readonly AnimationFloat _parameter;
    private readonly List<AnimationBlendSpace1DEntry> _entries = new();
    private AnimationPose? _built;

    internal AnimationBlendSpace1DBuilder(AnimationGraph3D graph, AnimationFloat parameter)
    {
        _graph = graph;
        _parameter = parameter;
    }

    public AnimationBlendSpace1DBuilder Entry(float position, AnimationClipSource clip)
    {
        EnsureNotBuilt();
        AnimationGuards.RequireFinite(position, nameof(position));
        clip.Validate(nameof(clip));
        _entries.Add(new AnimationBlendSpace1DEntry(position, clip));
        return this;
    }

    public AnimationPose Build() => _built ??= _graph.AddBlendSpace1D(_parameter, _entries);

    public static implicit operator AnimationPose(AnimationBlendSpace1DBuilder builder) => builder.Build();

    private void EnsureNotBuilt()
    {
        if (_built.HasValue)
            throw new InvalidOperationException("BlendSpace1D has already been built.");
    }
}
