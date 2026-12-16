using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

internal static partial class TimelineBlendCoordinator
{
    private static readonly Dictionary<BlendKey, Ownership> Owned = new();
    private static readonly HashSet<BlendKey> ReportedMismatches = new();

    // Unit tests capture value type mismatches here instead of calling the native log.
    private static Action<string> _errorSink = LogError;

    internal static void SetErrorSinkForTests(Action<string>? errorSink) => _errorSink = errorSink ?? LogError;

    private static void LogError(string message) => Debug.LogError(message, "Timeline");

    /// <summary>
    /// The players that drive one property, its value type, and how to write back the value the
    /// first of them found; null when the binder could not read it.
    /// </summary>
    private sealed class Ownership(Type valueType, Action? restore, Func<Action?> captureCurrent)
    {
        public readonly HashSet<TimelinePlayer> Owners = new(ReferenceEqualityComparer.Instance);

        public Type ValueType => valueType;

        public Action? Restore => restore;
        public Func<Action?> CaptureCurrent => captureCurrent;
    }

    /// <summary>
    /// Make <paramref name="owner"/> an owner of the property <paramref name="binder"/> writes on
    /// <paramref name="entity"/>, before it posts this frame's value. The first owner captures the
    /// property's current value. Returns false, after reporting, when the property holds another
    /// value type, and the post must be dropped.
    /// </summary>
    internal static bool Claim<T>(TimelinePlayer owner, EntityRef entity, ITrackBinder<T> binder, out BlendKey key)
    {
        string propertyPath = binder.PropertyPath;
        ArgumentNullException.ThrowIfNull(propertyPath);
        key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (Owned.TryGetValue(key, out var record))
        {
            if (record.ValueType != typeof(T))
            {
                ReportMismatch(key, record.ValueType, typeof(T));
                return false;
            }
            record.Owners.Add(owner);
            return true;
        }
        if (Pending.TryGetValue(key, out var entry) && entry.ValueType != typeof(T))
        {
            ReportMismatch(key, entry.ValueType, typeof(T));
            return false;
        }

        Action? restore = null;
        if (binder.TryRead(entity, out var original))
        {
            // A target destroyed or stripped of the component since is left alone.
            restore = () =>
            {
                if (binder.TryRead(entity, out _))
                    binder.Apply(entity, original);
            };
        }
        record = new Ownership(typeof(T), restore, () =>
        {
            if (!binder.TryRead(entity, out var value))
                return null;
            return () => binder.Apply(entity, value);
        });
        record.Owners.Add(owner);
        Owned[key] = record;
        return true;
    }

    /// <summary>
    /// Remove <paramref name="owner"/> from the owners of <paramref name="key"/>. The last owner
    /// to leave drops this frame's pending post and writes back the captured value right away,
    /// so a player that claims the property later in the frame captures that value again.
    /// </summary>
    internal static void Release(TimelinePlayer owner, BlendKey key, ref CallbackFailures failures)
    {
        if (!Owned.TryGetValue(key, out var record) || !record.Owners.Remove(owner) || record.Owners.Count > 0)
            return;
        Owned.Remove(key);
        Pending.Remove(key);
        try
        {
            record.Restore?.Invoke();
        }
        catch (Exception exception)
        {
            failures.Add(exception);
        }
    }

    private static bool OwnerAccepts(BlendKey key, Type valueType)
    {
        if (!Owned.TryGetValue(key, out var record) || record.ValueType == valueType)
            return true;
        ReportMismatch(key, record.ValueType, valueType);
        return false;
    }

    private static void ReportMismatch(BlendKey key, Type held, Type posted)
    {
        if (!ReportedMismatches.Add(key))
            return;
        var entity = new EntityRef(new Entity { Bits = key.EntityBits });
        _errorSink(
            $"timeline property '{key.PropertyPath}' on {entity} holds {held} values; "
                + $"a {posted} post to it was dropped"
        );
    }
}
