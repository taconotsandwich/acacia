namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder for <see cref="TimelineMethodCallClip"/>. When the playback head reaches a
/// method-call clip, the binder finds the named script on the resolved entity and invokes a
/// parameterless <c>void</c> method on it.
/// </summary>
/// <remarks>
/// <para>
/// Spec: the design notes section 4.3. The source generator registers, for every script
/// type, the public and internal parameterless void methods declared on it or on its base
/// classes below <see cref="AcaciaScript"/>. A clip names the script by its full name, or by
/// its simple name when no other script shares that name.
/// </para>
/// <para>
/// Only scripts are targets. A clip that has to act on a native component calls a script
/// method that does it.
/// </para>
/// </remarks>
public sealed class MethodCallBinder : ITrackBinder
{
    /// <inheritdoc/>
    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime)
    {
        // Method-call tracks dispatch only at clip enter; per-frame Evaluate is intentionally a
        // no-op so the player's fired-set bookkeeping is the single source of truth for
        // exactly-once semantics.
    }

    /// <inheritdoc/>
    public void OnClipEnter(EntityRef entity, TimelineClip clip)
    {
        if (clip is not TimelineMethodCallClip methodCall)
            throw new ArgumentException(
                "MethodCallBinder requires a TimelineMethodCallClip.",
                nameof(clip));

        ScriptMethodTable? table = ScriptRuntime.FindScriptMethods(methodCall.ComponentTypeName);
        if (table is null || !table.HasMethod(methodCall.MethodName))
            throw new InvalidOperationException(
                $"Timeline method call target '{methodCall.ComponentTypeName}.{methodCall.MethodName}' is not resolvable.");
        if (entity.Inner.Bits == 0)
            throw new InvalidOperationException("Timeline method call target is empty.");

        AcaciaScript script = table.Find(new Node(entity.Inner))
            ?? throw new InvalidOperationException(
                $"Timeline method call target does not have a '{table.FullName}' component.");
        table.Invoke(script, methodCall.MethodName);
    }
}
