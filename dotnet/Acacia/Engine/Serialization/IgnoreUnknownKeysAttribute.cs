namespace Acacia.Engine.Serialization;

/// <summary>
/// The data asset's file also carries keys only native code reads, so its codec loads the
/// keys it declares and skips the rest instead of rejecting them as unknown.
/// </summary>
[AttributeUsage(AttributeTargets.Class, Inherited = true)]
internal sealed class IgnoreUnknownKeysAttribute : Attribute
{
}
