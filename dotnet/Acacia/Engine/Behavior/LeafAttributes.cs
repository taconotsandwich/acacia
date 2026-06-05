
#nullable enable

using System;

namespace Acacia.Engine.Behavior;

/// <summary>
/// Marks a method as a behavior-graph <b>condition</b> leaf. The method must have the signature
/// <c>bool Method()</c>. The <c>LeafBindingGenerator</c> binds it into a <see cref="LeafTable"/>
/// under <see cref="Name"/> (or the method name when <see cref="Name"/> is <see langword="null"/>).
/// </summary>
/// <remarks>
/// The declaring class must be <c>partial</c>; the generator emits an <see cref="ILeafProvider"/>
/// implementation that registers every attributed method with no reflection (AOT-safe).
/// </remarks>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false, Inherited = false)]
public sealed class ConditionAttribute : Attribute
{
    /// <summary>Initializes a new instance of the <see cref="ConditionAttribute"/> class.</summary>
    /// <param name="name">The leaf name override; defaults to the method name when <see langword="null"/>.</param>
    public ConditionAttribute(string? name = null)
    {
        BehaviorGuards.RequireOptionalName(name, nameof(name));
        Name = name;
    }

    /// <summary>Gets the leaf name override, or <see langword="null"/> to use the method name.</summary>
    public string? Name { get; }

    /// <summary>Gets or sets an optional editor-palette category for this leaf.</summary>
    public string? Category { get; set; }

    /// <summary>Gets or sets an optional tooltip describing this leaf for the editor palette.</summary>
    public string? Tooltip { get; set; }
}

/// <summary>
/// Marks a method as a behavior-graph <b>task</b> leaf. The method must have the signature
/// <c>LayerStatus Method()</c>; it may report <see cref="LayerStatus.Running"/> across ticks. The
/// <c>LeafBindingGenerator</c> binds it into a <see cref="LeafTable"/> under <see cref="Name"/>
/// (or the method name when <see cref="Name"/> is <see langword="null"/>).
/// </summary>
/// <remarks>
/// The declaring class must be <c>partial</c>; the generator emits an <see cref="ILeafProvider"/>
/// implementation that registers every attributed method with no reflection (AOT-safe).
/// </remarks>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false, Inherited = false)]
public sealed class TaskAttribute : Attribute
{
    /// <summary>Initializes a new instance of the <see cref="TaskAttribute"/> class.</summary>
    /// <param name="name">The leaf name override; defaults to the method name when <see langword="null"/>.</param>
    public TaskAttribute(string? name = null)
    {
        BehaviorGuards.RequireOptionalName(name, nameof(name));
        Name = name;
    }

    /// <summary>Gets the leaf name override, or <see langword="null"/> to use the method name.</summary>
    public string? Name { get; }

    /// <summary>Gets or sets an optional editor-palette category for this leaf.</summary>
    public string? Category { get; set; }

    /// <summary>Gets or sets an optional tooltip describing this leaf for the editor palette.</summary>
    public string? Tooltip { get; set; }
}

/// <summary>
/// Marks a method as a behavior-graph <b>action</b> leaf. The method must have the signature
/// <c>void Method()</c> (fire-and-forget). The <c>LeafBindingGenerator</c> binds it into a
/// <see cref="LeafTable"/> under <see cref="Name"/> (or the method name when <see cref="Name"/> is
/// <see langword="null"/>).
/// </summary>
/// <remarks>
/// The declaring class must be <c>partial</c>; the generator emits an <see cref="ILeafProvider"/>
/// implementation that registers every attributed method with no reflection (AOT-safe).
/// </remarks>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false, Inherited = false)]
public sealed class ActionAttribute : Attribute
{
    /// <summary>Initializes a new instance of the <see cref="ActionAttribute"/> class.</summary>
    /// <param name="name">The leaf name override; defaults to the method name when <see langword="null"/>.</param>
    public ActionAttribute(string? name = null)
    {
        BehaviorGuards.RequireOptionalName(name, nameof(name));
        Name = name;
    }

    /// <summary>Gets the leaf name override, or <see langword="null"/> to use the method name.</summary>
    public string? Name { get; }

    /// <summary>Gets or sets an optional editor-palette category for this leaf.</summary>
    public string? Category { get; set; }

    /// <summary>Gets or sets an optional tooltip describing this leaf for the editor palette.</summary>
    public string? Tooltip { get; set; }
}
