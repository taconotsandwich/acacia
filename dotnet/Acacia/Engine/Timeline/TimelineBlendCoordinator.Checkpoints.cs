namespace Acacia.Engine.Timeline;

public static partial class TimelineBlendCoordinator
{
    private static ulong s_checkpointGeneration;

    internal static CheckpointOwnership CaptureOwnership(IReadOnlyList<TimelinePlayer> players) => new(players);

    internal sealed class CheckpointOwnership
    {
        private readonly HashSet<TimelinePlayer> _players;
        private readonly Dictionary<BlendKey, Ownership> _saved = new();
        private readonly Dictionary<BlendKey, Action> _values = new();
        private readonly ulong _generation = s_checkpointGeneration;

        internal CheckpointOwnership(IReadOnlyList<TimelinePlayer> players)
        {
            _players = new(players, ReferenceEqualityComparer.Instance);
            Validate();
            foreach (var (key, record) in Owned)
            {
                if (!record.Owners.Overlaps(_players))
                    continue;
                var copy = new Ownership(record.ValueType, record.Restore, record.CaptureCurrent);
                copy.Owners.UnionWith(record.Owners);
                _saved.Add(key, copy);
                _values.Add(
                    key,
                    record.CaptureCurrent()
                        ?? throw new InvalidOperationException(
                            $"Cannot checkpoint unreadable property '{key.PropertyPath}'."
                        )
                );
            }
        }

        internal void Validate()
        {
            if (_generation != s_checkpointGeneration)
                throw new InvalidOperationException("Timeline play session ended since capture.");
            if (Pending.Count != 0)
                throw new InvalidOperationException("Flush timeline properties before capture or restore.");
            foreach (var (key, record) in Owned)
            {
                if (
                    (record.Owners.Overlaps(_players) || _saved.ContainsKey(key)) && !record.Owners.IsSubsetOf(_players)
                )
                    throw new InvalidOperationException(
                        $"Checkpoint must include every owner of '{key.PropertyPath}'."
                    );
            }
            foreach (var (key, record) in _saved)
                if (record.CaptureCurrent() is null)
                    throw new InvalidOperationException(
                        $"Checkpoint property '{key.PropertyPath}' is no longer available."
                    );
        }

        internal void Restore(ref CallbackFailures failures)
        {
            foreach (var (key, record) in Owned.ToArray())
            {
                if (!record.Owners.Overlaps(_players))
                    continue;
                Owned.Remove(key);
                if (_saved.ContainsKey(key))
                    continue;
                try
                {
                    record.Restore?.Invoke();
                }
                catch (Exception exception)
                {
                    failures.Add(exception);
                }
            }
            foreach (var (key, record) in _saved)
            {
                var copy = new Ownership(record.ValueType, record.Restore, record.CaptureCurrent);
                copy.Owners.UnionWith(record.Owners);
                Owned[key] = copy;
                try
                {
                    _values[key]();
                }
                catch (Exception exception)
                {
                    failures.Add(exception);
                }
            }
        }
    }
}
