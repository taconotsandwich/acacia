using System;

namespace Microsoft.CodeAnalysis
{
    /// <summary>
    /// The compiler hides internal types marked with this attribute from assemblies that reference
    /// the one declaring them, so an embedded marker may be declared in every assembly.
    /// </summary>
    [Embedded]
    [AttributeUsage(AttributeTargets.All, AllowMultiple = false, Inherited = false)]
    internal sealed class EmbeddedAttribute : Attribute { }
}
