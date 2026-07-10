using System.Runtime.Loader;

namespace Acacia.Engine;

internal static class GameplayRegistrationOwner
{
    internal static AssemblyLoadContext? Resolve(params Delegate[] callbacks)
    {
        AssemblyLoadContext? owner = null;
        foreach (Delegate callback in callbacks)
        {
            ArgumentNullException.ThrowIfNull(callback);
            AssemblyLoadContext? candidate = Resolve(callback);
            if (candidate is null)
                continue;
            if (owner is not null && !ReferenceEquals(owner, candidate))
            {
                throw new InvalidOperationException(
                    "Generated callbacks from different collectible gameplay contexts cannot share one registration.");
            }
            owner = candidate;
        }
        return owner;
    }

    private static AssemblyLoadContext? Resolve(Delegate callback)
    {
        AssemblyLoadContext? owner = Resolve(callback.Method.Module.Assembly);
        if (owner is not null)
            return owner;
        if (callback.Target is not null)
        {
            owner = Resolve(callback.Target.GetType().Assembly);
            if (owner is not null)
                return owner;
        }
        if (callback.Method.IsGenericMethod)
        {
            foreach (Type argument in callback.Method.GetGenericArguments())
            {
                owner = Resolve(argument.Assembly);
                if (owner is not null)
                    return owner;
            }
        }
        return null;
    }

    private static AssemblyLoadContext? Resolve(System.Reflection.Assembly assembly)
    {
        AssemblyLoadContext? owner = AssemblyLoadContext.GetLoadContext(assembly);
        return assembly.IsCollectible || owner?.IsCollectible == true ? owner : null;
    }
}
