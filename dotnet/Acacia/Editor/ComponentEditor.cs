using System.Text.Json.Nodes;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

/// <summary>
/// Base of every component editor. Derive from <see cref="ComponentEditor{T}"/>:
/// the editor finds each subclass by its base class and creates it the first
/// time its section shows or one of its hooks runs.
/// </summary>
public abstract partial class ComponentEditor
{
    private protected ComponentEditor()
    {
    }

    internal abstract ComponentEditorReply Run(ComponentEditorRequest request);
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
    protected virtual void OnAdded(InspectorTarget<T> target)
    {
    }

    /// <summary>
    /// Runs before a commit of <paramref name="changed"/>, with the target
    /// holding the proposed values, which it may not set. A refusal drops the
    /// commit unless it carries a fix; the fix's edits then go ahead with it.
    /// </summary>
    protected virtual ValidationResult Validate(InspectorTarget<T> target, PropertyPath changed) =>
        ValidationResult.Ok;

    /// <summary>Runs after an accepted commit of <paramref name="changed"/>.</summary>
    protected virtual void OnChanged(InspectorTarget<T> target, PropertyPath changed)
    {
    }

    /// <summary>
    /// Whether Frame Selected frames the component's node by
    /// <see cref="GetFrameBounds"/> rather than by the node's own bounds.
    /// </summary>
    protected virtual bool HasFrameBounds => false;

    /// <summary>
    /// The box Frame Selected frames the component's node by, in the node's
    /// own space; a 2D node reads its X and Y. Asked only when
    /// <see cref="HasFrameBounds"/> is true, with a target it may not set.
    /// </summary>
    protected virtual Bounds3D GetFrameBounds(InspectorTarget<T> target) => default;

    internal sealed override ComponentEditorReply Run(ComponentEditorRequest request)
    {
        var target = new InspectorTarget<T>(request.Values);
        var changed = new PropertyPath(request.Changed ?? string.Empty);
        switch (request.Hook)
        {
            case ComponentEditorRequest.AddedHook:
                OnAdded(target);
                return target.Reply(null);
            case ComponentEditorRequest.ValidateHook:
                target.ReadOnly = true;
                var result = Validate(target, changed);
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
                OnChanged(target, changed);
                return target.Reply(null);
            case ComponentEditorRequest.FrameBoundsHook:
                if (!HasFrameBounds)
                {
                    return target.Reply(null);
                }

                target.ReadOnly = true;
                return target.Reply(null, ComponentFrameBounds.Of(GetFrameBounds(target)));
            default:
                throw new ArgumentException($"Unknown component editor hook '{request.Hook}'.", nameof(request));
        }
    }
}

/// <summary>What <see cref="ComponentEditor{T}"/>'s <c>Validate</c> makes of a proposed commit.</summary>
public readonly struct ValidationResult
{
    private readonly string? message;

    private ValidationResult(string message, Action? fix)
    {
        this.message = message;
        Fix = fix;
    }

    /// <summary>The commit goes ahead.</summary>
    public static ValidationResult Ok => default;

    public bool IsOk => message is null;

    /// <summary>Why the commit was refused; empty when it was not.</summary>
    public string Message => message ?? string.Empty;

    internal Action? Fix { get; }

    /// <summary>
    /// Refuse the commit and report <paramref name="message"/>. With
    /// <paramref name="fix"/>, which sets fields on the target, the commit goes
    /// ahead with the fixed values instead of being dropped.
    /// </summary>
    public static ValidationResult Refuse(string message, Action? fix = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(message);
        return new ValidationResult(message, fix);
    }
}

/// <summary>One hook the native editor asks a component editor to run.</summary>
internal sealed record ComponentEditorRequest(
    string Hook,
    string ComponentType,
    string? Changed,
    JsonObject Values)
{
    public const string AddedHook = "added";
    public const string ValidateHook = "validate";
    public const string ChangedHook = "changed";
    public const string FrameBoundsHook = "frameBounds";
}

/// <summary>One field a hook set: its path and its value in the inspector's text form.</summary>
internal sealed record ComponentFieldEdit(string Path, string Value);

internal sealed record ComponentEditorRefusal(string Message, bool Fixed);

/// <summary>A box by its center and half-size, as <c>GetFrameBounds</c> gives it.</summary>
internal sealed record ComponentFrameBounds(float[] Center, float[] Extents)
{
    public static ComponentFrameBounds Of(Bounds3D bounds) => new(
        [bounds.Center.X, bounds.Center.Y, bounds.Center.Z],
        [bounds.Extents.X, bounds.Extents.Y, bounds.Extents.Z]);
}

internal sealed record ComponentEditorReply(
    IReadOnlyList<ComponentFieldEdit> Edits,
    ComponentEditorRefusal? Refusal,
    ComponentFrameBounds? FrameBounds = null);
