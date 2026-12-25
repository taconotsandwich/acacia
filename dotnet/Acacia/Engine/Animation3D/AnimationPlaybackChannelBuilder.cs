#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal sealed class AnimationPlaybackChannelBuilder
{
    private readonly AnimationGraph3D _graph;
    private readonly List<AnimationStateDescriptor> _states = new();
    private AnimationNodeId? _id;
    private AnimationPose? _built;

    internal AnimationPlaybackChannelBuilder(AnimationGraph3D graph) => _graph = graph;

    /// <summary>Adds a state like <see cref="State"/> and returns what plays it.</summary>
    public AnimationState AddState(string name, AnimationPose pose, params string[] tags)
    {
        State(name, pose, tags);
        _id ??= _graph.NextNode();
        return new AnimationState(_id.Value, checked((ushort)(_states.Count - 1)), name);
    }

    public AnimationPlaybackChannelBuilder State(string name, AnimationPose pose, params string[] tags)
    {
        EnsureNotBuilt();
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        if (pose.Id.IsEmpty)
            throw new ArgumentException("Animation pose handle is empty.", nameof(pose));
        if (_states.Any(state => state.Name == name))
            throw new InvalidOperationException($"Animation state '{name}' already exists.");
        ArgumentNullException.ThrowIfNull(tags);
        foreach (var tag in tags)
            ArgumentException.ThrowIfNullOrWhiteSpace(tag);
        _states.Add(new AnimationStateDescriptor(name, pose.Id, tags.ToArray()));
        return this;
    }

    public AnimationPose Build() => _built ??= _graph.AddPlaybackChannel(_id, _states);

    public static implicit operator AnimationPose(AnimationPlaybackChannelBuilder builder) => builder.Build();

    private void EnsureNotBuilt()
    {
        if (_built.HasValue)
            throw new InvalidOperationException("PlaybackChannel has already been built.");
    }
}
