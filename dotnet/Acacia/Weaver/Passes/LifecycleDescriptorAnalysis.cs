using Acacia.Shared;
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
        foreach (LifecycleCallback callback in LifecycleCallbackContract.Callbacks)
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
                callback.CallbackBit,
                mode,
                managedStateTypeIds));
        }
        return descriptors;
    }
}
