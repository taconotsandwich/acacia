namespace Acacia.Weaver.Passes;

public sealed class LifecycleDescriptorPass : IWeaverPass
{
    public string Name => "lifecycle-descriptors";

    public bool Apply(WeaveContext context)
    {
        var descriptors = LifecycleDescriptorAnalysis.Analyze(context.Module);
        return LifecycleDescriptorEmitter.Emit(context.Module, descriptors);
    }
}
