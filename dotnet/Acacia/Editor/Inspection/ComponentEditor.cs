using System.Text.Json.Nodes;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

/// <summary>
/// Base of every component editor. Subclass directly with
/// <see cref="CustomComponentEditorAttribute"/> to target an engine component
/// or Rust script by descriptor key, or subclass <see cref="ComponentEditor{T}"/>
/// for strongly-typed C# script editors.
/// </summary>
public abstract partial class ComponentEditor
{
    /// <summary>Initializes a descriptor-targeted or typed component editor.</summary>
    protected ComponentEditor() { }

    /// <summary>Runs inside the attach undo step when the component is added.</summary>
    protected virtual void OnAdded(InspectorTarget target) { }

    /// <summary>
    /// Runs before a commit of <paramref name="changed"/>, with the target
    /// holding the proposed values, which it may not set. A refusal drops the
    /// commit unless it carries a fix; the fix's edits then go ahead with it.
    /// </summary>
    protected virtual ValidationResult Validate(InspectorTarget target, PropertyPath changed) => ValidationResult.Ok;

    /// <summary>Runs after an accepted commit of <paramref name="changed"/>.</summary>
    protected virtual void OnChanged(InspectorTarget target, PropertyPath changed) { }

    /// <summary>
    /// Local-space bounds used by Frame Selected, or <see langword="null"/> for
    /// default bounds, with a target it may not set.
    /// </summary>
    protected virtual Aabb3D? GetFrameBounds(InspectorTarget target) => null;

    internal virtual InspectorTarget CreateTarget(JsonObject values) => new(values, GetType().Assembly);

    internal virtual void InvokeAdded(InspectorTarget target) => OnAdded(target);

    internal virtual ValidationResult InvokeValidate(InspectorTarget target, PropertyPath changed) =>
        Validate(target, changed);

    internal virtual void InvokeChanged(InspectorTarget target, PropertyPath changed) => OnChanged(target, changed);

    internal virtual Aabb3D? InvokeFrameBounds(InspectorTarget target) => GetFrameBounds(target);

    internal ComponentEditorReply Run(ComponentEditorRequest request)
    {
        var target = CreateTarget(request.Values);
        var changed = new PropertyPath(request.Changed ?? string.Empty);
        switch (request.Hook)
        {
            case ComponentEditorRequest.AddedHook:
                InvokeAdded(target);
                return target.Reply(null);
            case ComponentEditorRequest.ValidateHook:
                target.ReadOnly = true;
                var result = InvokeValidate(target, changed);
                if (result.IsOk)
                {
                    return target.Reply(null);
                }

                if (result.Fix is null)
                {
                    return target.Reply(new ComponentEditorRefusal(result.Message, Fixed: false));
                }

                target.ReadOnly = false;
                result.Fix();
                return target.Reply(new ComponentEditorRefusal(result.Message, Fixed: true));
            case ComponentEditorRequest.ChangedHook:
                InvokeChanged(target, changed);
                return target.Reply(null);
            case ComponentEditorRequest.FrameBoundsHook:
                target.ReadOnly = true;
                return target.Reply(null, InvokeFrameBounds(target));
            default:
                throw new ArgumentException($"Unknown component editor hook '{request.Hook}'.", nameof(request));
        }
    }
}

/// <summary>
/// Edits the script <typeparamref name="T"/> in the inspector. A type has one
/// editor: the one its project declares, else a package's, else the engine's.
/// Every field a hook sets goes into the undo step of the command it runs on.
/// </summary>
public abstract partial class ComponentEditor<T> : ComponentEditor
    where T : AcaciaScript
{
    /// <summary>Runs when the component is attached, inside the attach's undo step.</summary>
    protected virtual void OnAdded(InspectorTarget<T> target) { }

    /// <summary>
    /// Runs before a commit of <paramref name="changed"/>, with the target
    /// holding the proposed values, which it may not set. A refusal drops the
    /// commit unless it carries a fix; the fix's edits then go ahead with it.
    /// </summary>
    protected virtual ValidationResult Validate(InspectorTarget<T> target, PropertyPath changed) => ValidationResult.Ok;

    /// <summary>Runs after an accepted commit of <paramref name="changed"/>.</summary>
    protected virtual void OnChanged(InspectorTarget<T> target, PropertyPath changed) { }

    /// <summary>
    /// The box Frame Selected frames the component's node by, in the node's
    /// own space; a 2D node reads its X and Y. Return <see langword="null"/>
    /// to frame by the node's own bounds, with a target it may not set.
    /// </summary>
    protected virtual Aabb3D? GetFrameBounds(InspectorTarget<T> target) => null;

    protected sealed override void OnAdded(InspectorTarget target) { }

    protected sealed override ValidationResult Validate(InspectorTarget target, PropertyPath changed) =>
        ValidationResult.Ok;

    protected sealed override void OnChanged(InspectorTarget target, PropertyPath changed) { }

    protected sealed override Aabb3D? GetFrameBounds(InspectorTarget target) => null;

    internal sealed override InspectorTarget CreateTarget(JsonObject values) => new(values, typeof(T).Assembly);

    internal sealed override void InvokeAdded(InspectorTarget target) => OnAdded(new InspectorTarget<T>(target));

    internal sealed override ValidationResult InvokeValidate(InspectorTarget target, PropertyPath changed) =>
        Validate(new InspectorTarget<T>(target), changed);

    internal sealed override void InvokeChanged(InspectorTarget target, PropertyPath changed) =>
        OnChanged(new InspectorTarget<T>(target), changed);

    internal sealed override Aabb3D? InvokeFrameBounds(InspectorTarget target) =>
        GetFrameBounds(new InspectorTarget<T>(target));
}
