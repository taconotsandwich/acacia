using System.Diagnostics.CodeAnalysis;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

/// <summary>
/// A typed binder over a value store, standing in for a component property because engine tests
/// have no live world. An entity missing from the store reads like a destroyed entity or a
/// removed component.
/// </summary>
internal sealed class TimelineStoreBinder<T>(string propertyPath, Dictionary<EntityRef, T> store)
    : ITrackBinder<T>,
        ITimelineCheckpointBinder
{
    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context) =>
        TimelineTrackCheckpoint.Stateless;

    public readonly List<T> Writes = new();

    public string PropertyPath => propertyPath;

    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }

    public void Apply(EntityRef entity, T value)
    {
        store[entity] = value;
        Writes.Add(value);
    }

    public bool TryRead(EntityRef entity, [MaybeNullWhen(false)] out T value) => store.TryGetValue(entity, out value);
}
