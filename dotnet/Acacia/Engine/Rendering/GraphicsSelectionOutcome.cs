#nullable enable

namespace Acacia.Engine.Rendering;

internal enum GraphicsSelectionOutcome
{
    EnumerationFailed,
    BackendIdentityMismatch,
    RejectedBySoftwarePolicy,
    MissingRequirements,
    OpenFailed,
    Selected,
}
