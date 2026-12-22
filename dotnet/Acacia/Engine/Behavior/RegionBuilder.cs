#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Base type for region builders.</summary>
internal abstract class RegionBuilder
{
    /// <summary>Builds the immutable region descriptor.</summary>
    internal abstract RegionDescriptor BuildRegion();
}
