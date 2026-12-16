using System;

namespace Acacia
{
    /// <summary>
    /// Marks an item that deliberately has no Rust twin. The Rust twin check leaves the item out,
    /// and the reason says why the difference is deliberate; an empty reason is an error.
    /// </summary>
    /// <remarks>
    /// The type is internal and embedded in every script-facing assembly, so game assemblies never
    /// see it and no two assemblies' copies conflict.
    /// </remarks>
    [Microsoft.CodeAnalysis.Embedded]
    [AttributeUsage(
        AttributeTargets.Class
            | AttributeTargets.Struct
            | AttributeTargets.Enum
            | AttributeTargets.Interface
            | AttributeTargets.Delegate
            | AttributeTargets.Method
            | AttributeTargets.Constructor
            | AttributeTargets.Property
            | AttributeTargets.Field
            | AttributeTargets.Event,
        AllowMultiple = false,
        Inherited = false
    )]
    internal sealed class NoRustTwinAttribute : Attribute
    {
        public NoRustTwinAttribute(string reason)
        {
            Reason = reason;
        }

        public string Reason { get; }
    }
}
