namespace Acacia.Editor.Build;

public sealed record BuildOptions
{
    public static BuildOptions Default { get; } = new();

    public bool Clean { get; init; }

    public bool RunAfterBuild { get; init; }
}
