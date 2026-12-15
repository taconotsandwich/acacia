namespace Acacia.Engine.Serialization;

internal readonly record struct ScriptReferenceCanonicalSlot(
    int Offset,
    ScriptReferenceCanonicalIdentity Identity);
