namespace Acacia.Weaver.Passes;

/// <summary>
/// One transformation applied to a game assembly's IL.
/// </summary>
/// <remarks>
/// The weaver runs an ordered list of passes over each assembly. This skeleton
/// ships only <see cref="MarkerPass"/>; later stages add field- and
/// property-access rewriting passes behind this same interface, so the driver,
/// resolver, symbol handling, and build integration never change again.
/// </remarks>
public interface IWeaverPass
{
    /// <summary>Stable identifier used in diagnostics.</summary>
    string Name { get; }

    /// <summary>
    /// Apply the transformation to <paramref name="context"/>'s module.
    /// </summary>
    /// <returns><c>true</c> if the module was modified.</returns>
    bool Apply(WeaveContext context);
}
