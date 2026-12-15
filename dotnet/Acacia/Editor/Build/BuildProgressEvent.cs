namespace Acacia.Editor.Build;

public sealed record BuildProgressEvent(
    BuildProfileId Profile,
    string Step,
    float Progress,
    string Message);
