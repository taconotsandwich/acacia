namespace Acacia.Engine;

public static partial class ScriptBridge
{
    internal static void InvokeMethod(ScriptDispatchMethodEntry entry, byte[] arguments)
    {
        AcaciaScript behaviour = RequireBehaviour(entry.GcHandle, nameof(InvokeMethod));
        BindScript(behaviour, entry.EntityBits);
        if (behaviour.ScriptTypeId != entry.TypeId ||
            behaviour.AttachmentIdentity != entry.AttachmentIdentity)
            throw new ScriptDispatchFatalException("Method dispatch targets a stale script attachment.");
        if (behaviour is not IGeneratedScriptMethods methods)
            throw new ScriptDispatchFatalException("Script has no generated method dispatcher.");
        InvokeAsCurrent(
            behaviour,
            (methods, entry.MethodId, arguments),
            static call => call.methods.InvokeScriptMethod(call.MethodId, call.arguments));
    }
}
