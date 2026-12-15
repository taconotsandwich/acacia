#nullable enable

namespace Acacia.Engine.Rendering;

public enum GraphicsSelectionOutcome
{
    EnumerationFailed,
    BackendIdentityMismatch,
    RejectedBySoftwarePolicy,
    MissingRequirements,
    OpenFailed,
    Selected,
}
