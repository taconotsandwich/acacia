using Acacia.Shared;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

internal static class LifecycleCallbackResolver
{
    internal static MethodDefinition? Resolve(TypeDefinition script, LifecycleCallback callback)
    {
        TypeDefinition? interfaceOwner = FindInterfaceOwner(script, callback.InterfaceFullName);
        if (interfaceOwner is null)
            return null;

        MethodDefinition? mapped = FindExplicitImplementation(
            interfaceOwner,
            callback.InterfaceFullName,
            callback.MethodName
        );
        mapped ??= FindImplicitImplementation(interfaceOwner, callback.MethodName);
        if (mapped is null)
            return null;

        return FindMostDerivedOverride(script, mapped);
    }

    internal static bool IsScriptOwnedType(TypeReference candidate, TypeDefinition script)
    {
        for (
            TypeDefinition? current = script;
            current is not null && current.FullName != ManagedTypeNames.AcaciaScript;
            current = ResolveBase(current)
        )
        {
            if (SameType(candidate, current))
                return true;
        }
        return false;
    }

    private static TypeDefinition? FindInterfaceOwner(TypeDefinition script, string interfaceFullName)
    {
        for (TypeDefinition? current = script; current is not null; current = ResolveBase(current))
        {
            if (
                current.Interfaces.Any(implementation =>
                    IsEngineInterface(implementation.InterfaceType, interfaceFullName)
                )
            )
            {
                return current;
            }
        }
        return null;
    }

    private static MethodDefinition? FindExplicitImplementation(
        TypeDefinition owner,
        string interfaceFullName,
        string methodName
    )
    {
        return owner.Methods.FirstOrDefault(method =>
            method.Overrides.Any(overridden =>
                overridden.Name == methodName && IsEngineInterface(overridden.DeclaringType, interfaceFullName)
            )
        );
    }

    private static MethodDefinition? FindImplicitImplementation(TypeDefinition owner, string methodName)
    {
        for (TypeDefinition? current = owner; current is not null; current = ResolveBase(current))
        {
            MethodDefinition? method = current.Methods.FirstOrDefault(candidate =>
                candidate.Name == methodName
                && !candidate.IsStatic
                && candidate.Parameters.Count == 0
                && candidate.ReturnType.MetadataType == MetadataType.Void
            );
            if (method is not null)
                return method;
        }
        return null;
    }

    private static MethodDefinition FindMostDerivedOverride(TypeDefinition script, MethodDefinition mapped)
    {
        if (!mapped.IsVirtual || mapped.IsFinal)
            return mapped;

        for (
            TypeDefinition? current = script;
            current is not null && !SameType(current, mapped.DeclaringType);
            current = ResolveBase(current)
        )
        {
            MethodDefinition? method = current.Methods.FirstOrDefault(candidate =>
                candidate.Name == mapped.Name
                && candidate.IsVirtual
                && !candidate.IsNewSlot
                && SameSignature(candidate, mapped)
            );
            if (method is not null)
                return method;
        }
        return mapped;
    }

    private static bool SameSignature(MethodReference left, MethodReference right) =>
        left.Parameters.Count == right.Parameters.Count
        && left.ReturnType.FullName == right.ReturnType.FullName
        && left.Parameters.Zip(right.Parameters)
            .All(pair => pair.First.ParameterType.FullName == pair.Second.ParameterType.FullName);

    private static bool IsEngineInterface(TypeReference type, string fullName)
    {
        if (type.FullName != fullName)
            return false;
        return type.Scope switch
        {
            AssemblyNameReference assembly => assembly.Name == "Acacia.Engine",
            ModuleDefinition module => module.Assembly.Name.Name == "Acacia.Engine",
            _ => false,
        };
    }

    private static bool SameType(TypeReference left, TypeReference right) =>
        left.FullName == right.FullName && ScopeName(left) == ScopeName(right);

    private static string? ScopeName(TypeReference type) =>
        type.Scope switch
        {
            AssemblyNameReference assembly => assembly.Name,
            ModuleDefinition module => module.Assembly.Name.Name,
            _ => type.Scope?.Name,
        };

    private static TypeDefinition? ResolveBase(TypeDefinition type)
    {
        try
        {
            return type.BaseType?.Resolve();
        }
        catch (AssemblyResolutionException)
        {
            return null;
        }
    }
}
