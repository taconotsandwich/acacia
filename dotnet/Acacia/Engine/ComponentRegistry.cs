namespace Acacia.Engine;

internal static partial class ComponentRegistry
{
    private static readonly Dictionary<Type, ManagedComponentKind> NativeKinds = new();

    internal static ManagedComponentKind NativeKind(Component component) =>
        NativeKinds.TryGetValue(component.GetType(), out var kind)
            ? kind
            : throw new InvalidOperationException($"Component {component.GetType().Name} has no native kind.");

    /// <summary>The native kind of engine component type <paramref name="type"/>, when it has one.</summary>
    internal static bool TryGetKind(Type type, out ManagedComponentKind kind) =>
        NativeKinds.TryGetValue(type, out kind);

    internal static bool TryGet<T>(Entity entity, out T? component)
        where T : Component
    {
        if (TryCreateNative(entity, out component))
            return true;

        return ScriptLookup.TryGet(entity, out component);
    }

    private static bool TryCreateNative<T>(Entity entity, out T? component)
        where T : Component
    {
        component = null;

        if (TryGetNativeKind<T>(out var kind))
        {
            component = CreateIfPresent<T>(entity, kind);
            return component != null;
        }

        if (TryGetNativeCategory<T>(out var category) && TryCreateFirst<T>(entity, category, out component))
        {
            return true;
        }

        return false;
    }

    private static bool TryCreateFirst<T>(Entity entity, NativeComponentCategory category, out T? component)
        where T : Component
    {
        unsafe
        {
            uint kind;
            if (NativeMethods.acacia_component_first(entity, (uint)category, (nint)(&kind)) == StatusCode.Ok)
            {
                var managedKind = (ManagedComponentKind)kind;
                component =
                    NativeComponentCache.GetOrCreate(entity, managedKind, () =>
                        CreateNativeComponent(entity, managedKind)
                    ) as T;
                return component != null;
            }
        }
        component = null;
        return false;
    }

    private static T? CreateIfPresent<T>(Entity entity, ManagedComponentKind kind)
        where T : Component
    {
        if (NativeMethods.acacia_component_exists(entity, (uint)kind) != StatusCode.Ok)
        {
            NativeComponentCache.Remove(entity, kind);
            return null;
        }

        return NativeComponentCache.GetOrCreate(entity, kind, () => CreateNativeComponent(entity, kind)) is T typed
            ? typed
            : null;
    }
}
