using System;
using System.Collections.Generic;
using System.Text;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

internal static class LifecycleManagedStateKeys
{
    private const string EngineAssemblyName = "Acacia.Engine";
    private const string ScriptBaseFullName = ManagedTypeNames.AcaciaScript;

    internal static bool TryCollect(
        TypeDefinition script,
        out IReadOnlyList<ulong> typeIds)
    {
        var ids = new List<ulong>();
        var visited = new HashSet<string>(StringComparer.Ordinal);
        TypeDefinition current = script;
        while (true)
        {
            string identity = $"{current.Module.Assembly.Name.FullName}:{current.FullName}";
            if (!visited.Add(identity))
            {
                typeIds = Array.Empty<ulong>();
                return false;
            }

            if (!IsEngineType(current))
                ids.Add(TypeId(current));

            TypeReference? baseType = current.BaseType;
            if (baseType is null)
            {
                typeIds = Array.Empty<ulong>();
                return false;
            }
            if (IsScriptBase(baseType))
            {
                typeIds = ids;
                return true;
            }

            TypeDefinition? resolved = TryResolve(baseType);
            if (resolved is null)
            {
                typeIds = Array.Empty<ulong>();
                return false;
            }
            current = resolved;
        }
    }

    internal static ulong TypeId(TypeReference type)
    {
        string fullName = type.FullName.Replace('/', '.');
        return XxHash64.Hash(Encoding.UTF8.GetBytes(fullName));
    }

    private static bool IsScriptBase(TypeReference type) =>
        type.FullName == ScriptBaseFullName && ScopeName(type) == EngineAssemblyName;

    private static bool IsEngineType(TypeDefinition type) =>
        type.Module.Assembly.Name.Name == EngineAssemblyName;

    private static string? ScopeName(TypeReference type) => type.Scope switch
    {
        AssemblyNameReference assembly => assembly.Name,
        ModuleDefinition module => module.Assembly.Name.Name,
        _ => type.Scope?.Name,
    };

    private static TypeDefinition? TryResolve(TypeReference type)
    {
        try
        {
            return type.Resolve();
        }
        catch (AssemblyResolutionException)
        {
            return null;
        }
    }
}
