using System.Reflection;

namespace Acacia.Engine;

/// <summary>One subscribed handler: its delegate, its owner and its place in the run order.</summary>
internal abstract class InputHandler
{
    protected InputHandler(Delegate handler)
    {
        // A method group, or a lambda that captures only `this`, targets its
        // script; any other delegate belongs to the script whose callback is
        // subscribing it, else to the session.
        Owner = handler.Target as AcaciaScript ?? AcaciaScript.Current;
        Order = Owner?.GetType().GetCustomAttribute<ExecutionOrderAttribute>(inherit: true)?.Value ?? 0;
    }

    /// <summary>The script that owns the handler, or null when the session owns it.</summary>
    internal AcaciaScript? Owner { get; }

    /// <summary>The owner's <see cref="ExecutionOrderAttribute"/> value; 0 for the session.</summary>
    internal int Order { get; }

    /// <summary>Set when the handler leaves the table, so a dispatch already running skips it.</summary>
    internal bool Removed;

    internal abstract Delegate Delegate { get; }

    /// <summary>Called instead of running the handler while its owner is disabled.</summary>
    internal virtual void OnSkipped()
    {
    }

    /// <summary>Called once when the handler leaves the table.</summary>
    internal virtual void OnRemoved()
    {
    }
}
