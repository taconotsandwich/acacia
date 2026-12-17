using System;

namespace Acacia
{
    /// <summary>
    /// Declares that one Rust script item deliberately has no C# twin in this assembly. The C#
    /// twin check leaves the item out, and the reason says why the difference is deliberate; an
    /// empty reason is an error. The path is the Rust crate name with underscores, then
    /// <c>::</c>, then the item as the twin check displays it: <c>acacia_ui_api::UIRect</c> for a
    /// type, <c>acacia_ui_api::UIRect::from_points</c> for a member or variant, and
    /// <c>acacia_curve::sample_linear</c> for a free function or constant.
    /// </summary>
    /// <remarks>
    /// The type is internal and embedded in every script-facing assembly, so game assemblies never
    /// see it and no two assemblies' copies conflict.
    /// </remarks>
    [Microsoft.CodeAnalysis.Embedded]
    [AttributeUsage(AttributeTargets.Assembly, AllowMultiple = true, Inherited = false)]
    internal sealed class NoCSharpTwinAttribute : Attribute
    {
        public NoCSharpTwinAttribute(string rustPath, string reason)
        {
            RustPath = rustPath;
            Reason = reason;
        }

        public string RustPath { get; }

        public string Reason { get; }
    }
}
