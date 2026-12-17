namespace Acacia.Engine;

internal abstract record AudioEventParameterInfo(string Name, AudioEventParameterFlags Flags)
{
    public sealed record Continuous(string Name, AudioEventParameterFlags Flags, float Min, float Max, float Default)
        : AudioEventParameterInfo(Name, Flags);

    public sealed record Discrete(string Name, AudioEventParameterFlags Flags, int Min, int Max, int Default)
        : AudioEventParameterInfo(Name, Flags);

    public sealed record Labeled(
        string Name,
        AudioEventParameterFlags Flags,
        IReadOnlyList<string> Labels,
        uint Default
    ) : AudioEventParameterInfo(Name, Flags);
}
