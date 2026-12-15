namespace Acacia.Engine.Tests;

internal static class Stored
{
    /// <summary>A call whose type argument is open where it is written, so no reader is generated for it.</summary>
    public static bool TryGetAny<T>(StoredFields stored, string name, out T? value) => stored.TryGet(name, out value);
}
