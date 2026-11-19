
#nullable enable


namespace Acacia.Engine.Behavior;

/// <summary>
/// Declares a class deriving from <see cref="BehaviorTask"/> as a task type any graph can use. The
/// <c>LeafBindingGenerator</c> registers it under <see cref="Id"/> and describes it, with its
/// configuration fields, in the assembly's behavior task manifest.
/// </summary>
/// <remarks>
/// A task with configuration derives from <see cref="BehaviorTask{TConfig}"/>, where the configuration
/// is a <c>readonly record struct</c>: each constructor parameter is a field, required unless it has a
/// default. A field is a <c>bool</c>, <c>int</c>, <c>float</c>, <c>string</c>, enum,
/// <see cref="AssetRef{T}"/>, or typed identifier (a <c>readonly record struct</c> over one <c>uint</c>).
/// </remarks>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class BehaviorTaskTypeAttribute : Attribute
{
    /// <summary>Initializes a new instance of the <see cref="BehaviorTaskTypeAttribute"/> class.</summary>
    /// <param name="id">The stable identifier graphs reference this task type by.</param>
    public BehaviorTaskTypeAttribute(string id)
    {
        BehaviorGuards.RequireName(id, nameof(id));
        Id = id;
    }

    /// <summary>Gets the stable identifier graphs reference this task type by.</summary>
    public string Id { get; }

    /// <summary>Gets or sets an optional editor-palette category for this task type.</summary>
    public string? Category { get; set; }

    /// <summary>Gets or sets an optional tooltip describing this task type for the editor palette.</summary>
    public string? Tooltip { get; set; }
}

/// <summary>
/// Declares on a task configuration field that its values come from the assets other fields of the
/// configuration reference. The editor of <see cref="Domain"/> reads those assets and offers what they
/// hold; a value they no longer hold reports a diagnostic. With no asset referenced, the field stays
/// free text. Nothing reads this at run time.
/// </summary>
[AttributeUsage(AttributeTargets.Parameter, AllowMultiple = false, Inherited = false)]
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

/// <summary>
/// Declares on a task configuration field that a running task owns what the field's value names, so
/// that a second task claiming the same thing at the same time fails or takes it away. The editor
/// warns when two direct children of one <c>Parallel</c> do that. Nothing reads this at run time.
/// </summary>
[AttributeUsage(AttributeTargets.Parameter, AllowMultiple = false, Inherited = false)]
public sealed class BehaviorTaskClaimAttribute : Attribute
{
    /// <summary>Initializes a new instance of the <see cref="BehaviorTaskClaimAttribute"/> class.</summary>
    /// <param name="group">What is claimed; claims conflict only within one group.</param>
    public BehaviorTaskClaimAttribute(string group)
    {
        Group = group;
    }

    /// <summary>Gets what is claimed; claims conflict only within one group.</summary>
    public string Group { get; }

    /// <summary>Gets or sets the other fields that, with this one, say what is claimed.</summary>
    public string[]? With { get; set; }

    /// <summary>
    /// Gets or sets the enum field saying whether the task keeps its claim while it runs. Without one,
    /// it always does.
    /// </summary>
    public string? HeldWhile { get; set; }

    /// <summary>Gets or sets the member of <see cref="HeldWhile"/> under which the task keeps its claim.</summary>
    public string? HeldValue { get; set; }

    /// <summary>Gets or sets a value indicating whether an identifier of zero claims nothing.</summary>
    public bool ZeroIsFree { get; set; }
}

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
