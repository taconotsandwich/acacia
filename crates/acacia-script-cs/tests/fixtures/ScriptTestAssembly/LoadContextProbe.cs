using System.Runtime.Loader;
using Acacia.Engine;

namespace ScriptTestAssembly;

/// <summary>
/// Counts the load contexts it has run in that are still in memory. The runtime's own data
/// holds the list, since a reload takes everything static here away.
/// </summary>
public partial class LoadContextProbe : AcaciaScript, IAwake, IUpdate
{
    private const string Contexts = "ScriptTestAssembly.LoadContextProbe";

    public int InMemory;

    public void Awake()
    {
        var contexts = AppDomain.CurrentDomain.GetData(Contexts) as List<WeakReference> ?? new List<WeakReference>();
        contexts.Add(new WeakReference(AssemblyLoadContext.GetLoadContext(typeof(LoadContextProbe).Assembly)));
        AppDomain.CurrentDomain.SetData(Contexts, contexts);
    }

    public void Update()
    {
        // An unload ends when the last finalizer of its context has run, and one collection
        // finds what the finalizers of the one before let go.
        for (int i = 0; i < 10; i++)
        {
            GC.Collect();
            GC.WaitForPendingFinalizers();
        }
        var contexts = (List<WeakReference>)AppDomain.CurrentDomain.GetData(Contexts)!;
        InMemory = contexts.Count(context => context.IsAlive);
    }
}
