using System.Collections.Generic;
using System.Text;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

internal static class LifecycleDescriptorAnalysis
{
    internal static IReadOnlyList<LifecycleDescriptor> Analyze(ModuleDefinition module)
    {
        var descriptors = new List<LifecycleDescriptor>();
        foreach (TypeDefinition script in ImportFacadePass.EnumerateScripts(module))
        {
            string fullName = script.FullName.Replace('/', '.');
            ulong typeId = XxHash64.Hash(Encoding.UTF8.GetBytes(fullName));
            foreach (LifecycleCallback callback in LifecycleDescriptorModel.Callbacks)
            {
                MethodDefinition? method = LifecycleCallbackResolver.Resolve(script, callback);
                if (method is null)
                    continue;
                LifecycleAccessMode mode = LifecycleIlAnalyzer.Classify(
                    module,
                    script,
                    method);
                descriptors.Add(new LifecycleDescriptor(
                    script,
                    method,
                    typeId,
                    callback.Bit,
                    mode));
            }
        }
        return descriptors;
    }
}
