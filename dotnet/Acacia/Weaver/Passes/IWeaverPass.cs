namespace Acacia.Weaver.Passes;

/// <summary>
/// One transformation applied to a game assembly's IL.
/// </summary>
/// <remarks>
/// The weaver runs an ordered list of passes over each assembly. Compile-time
/// weaving applies field and lifecycle transformations before <see cref="MarkerPass"/>,
/// while import weaving applies facade and lifecycle transformations before the marker.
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
