using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder for <see cref="TimelineMethodCallClip"/>. When the playback head reaches a
/// method-call clip, the binder finds the named script on the resolved entity and invokes a
/// parameterless <c>void</c> method on it.
/// </summary>
/// <remarks>
/// <para>
/// The source generator registers, for every script type, the public and internal
/// parameterless void methods declared on it or on its base classes below
/// <see cref="AcaciaScript"/>. A clip names the script by its full name, or by its simple name
/// when no other script shares that name.
/// </para>
/// <para>
/// A name no C# script owns falls back to the Rust script method tables: a Rust full name
/// (<c>crate::Type</c>) always resolves there, and a simple name resolves there while no C#
/// script owns it. A simple name both languages own resolves in neither.
/// </para>
/// <para>
/// Only scripts are targets. A clip that has to act on a native component calls a script
/// method that does it.
/// </para>
/// </remarks>
internal sealed class MethodCallBinder : ITrackBinder, ITimelineCheckpointBinder
{
    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context) =>
        TimelineTrackCheckpoint.Stateless;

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
            throw new ArgumentException("MethodCallBinder requires a TimelineMethodCallClip.", nameof(clip));

        string typeName = methodCall.ComponentTypeName;
        ScriptMethodMatch managed = ScriptRuntime.MatchScriptMethods(typeName, out ScriptMethodTable? table);
        NativeMethodTarget native =
            managed == ScriptMethodMatch.FullName
                ? default
                : NativeScriptMethods.Lookup(typeName, methodCall.MethodName);

        if (table is not null && (managed == ScriptMethodMatch.FullName || native.Match == ScriptMethodMatch.None))
            InvokeManaged(entity, table, methodCall);
        else if (
            native.Match == ScriptMethodMatch.FullName
            || (native.Match == ScriptMethodMatch.SimpleName && managed == ScriptMethodMatch.None)
        )
            InvokeNative(entity, native, methodCall);
        else
            throw NotResolvable(methodCall);
    }

    private static void InvokeManaged(EntityRef entity, ScriptMethodTable table, TimelineMethodCallClip methodCall)
    {
        if (!table.HasMethod(methodCall.MethodName))
            throw NotResolvable(methodCall);
        if (entity.Inner.Bits == 0)
            throw EmptyTarget();

        AcaciaScript script = table.Find(new Node(entity.Inner)) ?? throw MissingScript(table.FullName);
        table.Invoke(script, methodCall.MethodName);
    }

    private static void InvokeNative(EntityRef entity, NativeMethodTarget native, TimelineMethodCallClip methodCall)
    {
        if (!native.HasMethod)
            throw NotResolvable(methodCall);
        if (entity.Inner.Bits == 0)
            throw EmptyTarget();

        StatusCode status = NativeScriptMethods.Invoke(entity.Inner, native.ScriptType, methodCall.MethodName);
        switch (status)
        {
            case StatusCode.Ok:
                return;
            case StatusCode.ComponentNotFound or StatusCode.EntityDead:
                throw MissingScript(methodCall.ComponentTypeName);
            default:
                throw new InvalidOperationException(
                    NativeErrors.Describe(
                        $"Timeline method call '{methodCall.ComponentTypeName}.{methodCall.MethodName}' failed",
                        status
                    )
                );
        }
    }

    private static InvalidOperationException NotResolvable(TimelineMethodCallClip methodCall) =>
        new($"Timeline method call target '{methodCall.ComponentTypeName}.{methodCall.MethodName}' is not resolvable.");

    private static InvalidOperationException EmptyTarget() => new("Timeline method call target is empty.");

    private static InvalidOperationException MissingScript(string typeName) =>
        new($"Timeline method call target does not have a '{typeName}' component.");
}
