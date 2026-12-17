#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>
/// Declares on a task configuration field that its values come from the assets other fields of the
/// configuration reference. The editor of <see cref="Domain"/> reads those assets and offers what they
/// hold; a value they no longer hold reports a diagnostic. With no asset referenced, the field stays
/// free text. Nothing reads this at run time.
/// </summary>
[AttributeUsage(AttributeTargets.Parameter, AllowMultiple = false, Inherited = false)]
[NoRustTwin("Rust declares no behavior task attribute.")]
public sealed class BehaviorTaskChoicesAttribute : Attribute
{
    /// <summary>Initializes a new instance of the <see cref="BehaviorTaskChoicesAttribute"/> class.</summary>
    /// <param name="domain">The graph domain whose editor reads the assets.</param>
    /// <param name="source">What that editor is asked to offer.</param>
    /// <param name="from">The asset fields of this configuration to read.</param>
    public BehaviorTaskChoicesAttribute(string domain, string source, params string[] from)
    {
        Domain = domain;
        Source = source;
        From = from;
    }

    /// <summary>Gets the graph domain whose editor reads the assets.</summary>
    public string Domain { get; }

    /// <summary>Gets what that editor is asked to offer.</summary>
    public string Source { get; }

    /// <summary>Gets the asset fields of this configuration to read.</summary>
    public string[] From { get; }

    /// <summary>Gets or sets what narrows the choices, in terms the domain's editor defines.</summary>
    public string? Filter { get; set; }

    /// <summary>Gets or sets the field of this configuration whose value narrows the choices.</summary>
    public string? FilterFrom { get; set; }
}
