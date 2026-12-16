namespace Acacia.Editor.Build;

public sealed record BuildProfile(
    BuildProfileId Id,
    string Name,
    BuildTarget Target,
    BuildConfiguration Configuration,
    string OutputPath,
    string StartupNodeAsset,
    bool Development,
    bool? Aot
);
