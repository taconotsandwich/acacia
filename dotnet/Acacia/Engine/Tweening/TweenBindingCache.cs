using System.Collections.Concurrent;
using System.Reflection;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Tweening;

internal static class TweenBindingCache
{
    private static readonly ConcurrentDictionary<(Type Owner, string Field, uint Component), TweenBinding> Cache =
        new();

    internal static TweenBinding GetOrAdd(Type owner, FieldInfo field)
    {
        if (!Ecs.TryGetComponentTypeId(owner, out uint component))
            throw TweenErrors.Create(
                TweenError.MissingBinding,
                "The component type has not been registered.",
                nameof(owner)
            );
        return Cache.GetOrAdd((owner, field.Name, component), static key => Build(key.Owner, key.Field, key.Component));
    }

    internal static void ResetForPlayExit() => Cache.Clear();

    private static TweenBinding Build(Type owner, string fieldName, uint componentType)
    {
        uint byteOffset = (uint)Marshal.OffsetOf(owner, fieldName).ToInt64();
        return new TweenBinding(componentType, byteOffset, fieldName);
    }
}
