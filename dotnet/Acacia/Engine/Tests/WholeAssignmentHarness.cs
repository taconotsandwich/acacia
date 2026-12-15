namespace Acacia.Engine.Tests;

internal sealed class WholeAssignmentHarness : AcaciaScript
{
    internal void ReplaceDictionary(Dictionary<string, int> value)
        => WriteWholeDictionaryValue(2, "Values", 13, 1, value);

    internal void ReplaceSet(HashSet<string> value)
        => WriteWholeHashSetValue(3, "Tags", 13, value);
}
