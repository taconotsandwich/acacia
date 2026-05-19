namespace Acacia.Engine;

/// <summary>
/// When placed on an AcaciaScript subclass, prevents more than one instance
/// of that script type from being attached to the same entity.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = true)]
public class DisallowMultipleComponentAttribute : Attribute { }
