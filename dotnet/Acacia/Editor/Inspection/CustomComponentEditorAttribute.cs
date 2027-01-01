namespace Acacia.Editor.Inspection;

/// <summary>
/// Declares the multi-edit capability of a <see cref="ComponentEditor"/>, and the component it edits
/// when its base does not name one.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class CustomComponentEditorAttribute : Attribute
{
    /// <summary>For a <see cref="ComponentEditor{T}"/>, whose <c>T</c> is the component it edits.</summary>
    public CustomComponentEditorAttribute() { }

    /// <summary>
    /// Targets an engine component or Rust script by descriptor key (see <see cref="ComponentTypes"/>).
    /// </summary>
    public CustomComponentEditorAttribute(string componentKey) => ComponentKey = componentKey;

    /// <summary>The descriptor key passed to <see cref="CustomComponentEditorAttribute(string)"/>, if any.</summary>
    public string? ComponentKey { get; }

    /// <summary>Whether the editor builds its GUI when multiple selected nodes share the component.</summary>
    public bool SupportsMultiEdit { get; init; }
}
