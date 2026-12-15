namespace Acacia.Engine.Tests;

/// <summary>
/// The lamp a test placed on an entity. Tests have no live world, so the generated
/// <c>Apply(EntityRef, T)</c> cannot find the lamp through <c>Node.Require</c>; the tracks below
/// look it up here and write it through the generated member setter instead.
/// </summary>
internal static class PropertyTrackLamps
{
    internal static readonly Dictionary<EntityRef, PropertyTrackLamp> Placed = new();
}
