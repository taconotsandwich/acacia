namespace Acacia.Engine.UI;

/// <summary>What <see cref="Element.CheckVisibility"/> looks at besides <c>display</c>.</summary>
/// <param name="VisibilityProperty">
/// Also answer <see langword="false"/> for an element whose <c>visibility</c> is not <c>visible</c>.
/// </param>
public readonly record struct CheckVisibilityOptions(bool VisibilityProperty = false);
