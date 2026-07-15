using System.Collections.Generic;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

internal static class LifecycleDescriptorAnalysis
{
    internal static IReadOnlyList<LifecycleDescriptor> Analyze(ModuleDefinition module)
    {
        var descriptors = new List<LifecycleDescriptor>();
        foreach (TypeDefinition script in ImportFacadePass.EnumerateScripts(module))
            descriptors.AddRange(AnalyzeScript(module, script));
        return descriptors;
    }

    internal static IReadOnlyList<LifecycleDescriptor> AnalyzeScript(
        ModuleDefinition module,
        TypeDefinition script)
    {
        var descriptors = new List<LifecycleDescriptor>();
        bool hierarchyResolved = LifecycleManagedStateKeys.TryCollect(
            script,
            out IReadOnlyList<ulong> managedStateTypeIds);
        ulong typeId = LifecycleManagedStateKeys.TypeId(script);
        foreach (LifecycleCallback callback in LifecycleDescriptorModel.Callbacks)
        {
            MethodDefinition? method = LifecycleCallbackResolver.Resolve(script, callback);
            if (method is null)
                continue;
            LifecycleAccessMode mode = callback.RequiresExclusiveRuntime || !hierarchyResolved
                ? LifecycleAccessMode.WorldExclusive
                : LifecycleIlAnalyzer.Classify(module, script, method);
            descriptors.Add(new LifecycleDescriptor(
                script,
                method,
                typeId,
                callback.Bit,
                mode,
                managedStateTypeIds));
        }
        return descriptors;
    }
}
