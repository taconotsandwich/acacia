using System.Buffers;
using System.Collections.Immutable;
using System.Numerics;
namespace Acacia.Engine.UI;

public readonly record struct UIActionId(uint Value)
{
    public static UIActionId None => default;
    public bool IsNone => Value == 0;
    public static UIActionId From(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        uint hash = 0x811c9dc5u;
        foreach (byte value in System.Text.Encoding.UTF8.GetBytes(name)) { hash ^= value; hash *= 0x01000193u; }
        return new(hash == 0 ? 1 : hash);
    }
}

public readonly record struct UIPresentationHit(ulong Window, UIElementId? Element, Vector2 Position, Vector2 Local)
{
    public bool Hit => Element.HasValue;
}

/// <summary>
/// A CSS selector list, such as <c>"#title"</c> or <c>".row > label"</c>, that
/// names elements by what they are rather than by one authored id.
/// </summary>
public readonly record struct UISelector(string Text);

public sealed partial class UIPresentation
{
    private readonly EntityRef _canvas;
    internal UIPresentation(EntityRef canvas) { _canvas = canvas; }

    public UICommandError? LastCommandError { get; private set; }

    // A canvas is reachable where its world runs, and also from a thread that
    // runs none but presents into it through a proxy the owning thread feeds,
    // such as an editor window's code on the editor session thread.
    private void EnsurePresented()
    {
        if (_canvas.Inner.Bits == 0 || NativeMethods.acacia_ui_presentation_canvas_alive(_canvas.Inner) == 0)
            throw new InvalidEntityException((uint)(_canvas.Inner.Bits & 0xFFFFFFFF));
    }

    private static unsafe UIWire.Result? TryExecuteCommand(
        uint kind,
        int argumentBytes,
        Action<UIMessageBuilder, Span<byte>> write,
        out StatusCode status)
    {
        using var builder = new UIMessageBuilder();
        Span<byte> arguments = stackalloc byte[argumentBytes];
        arguments.Clear();
        UIMessageBuilder.U64(arguments, 0, 1);
        write(builder, arguments);
        ReadOnlySpan<byte> input = builder.Finish(kind, arguments);
        nint result = 0;
        int length = 0;
        fixed (byte* bytes = input)
        {
            status = NativeMethods.acacia_ui_presentation_execute(
                (nint)bytes, input.Length, (nint)(&result), (nint)(&length));
        }
        if (status != StatusCode.Ok)
            return null;
        try { return UIWire.DecodeResult(new ReadOnlySpan<byte>((void*)result, length)); }
        finally { NativeMethods.acacia_ui_presentation_result_release(result, length); }
    }

    private UIWire.Result Call(uint kind, int argumentBytes, Action<UIMessageBuilder, Span<byte>> write)
    {
        EnsurePresented();
        UIWire.Result answer = TryExecuteCommand(kind, argumentBytes, write, out var status)
            ?? throw new InvalidOperationException(
                NativeErrors.Describe("Failed to execute UI presentation command", status));
        LastCommandError = answer.Error;
        return answer;
    }

    private UIWire.Result Target(uint kind, UIElementId element) =>
        Call(kind, UIAbi.UICommandTarget.Size, (_, a) => UIMessageBuilder.Element(a, UIAbi.UICommandTarget.element, element));

    public bool IsMounted => TryGetDocumentInstance(out _);
    public bool TryGetDocumentInstance(out UIDocumentInstanceId instance)
    {
        var answer = Call(UIAbi.UIPresentationCommand.TryGetDocumentInstance, UIAbi.UICommandCanvas.Size,
            (_, a) => UIMessageBuilder.U64(a, UIAbi.UICommandCanvas.canvas, _canvas.Inner.Bits));
        instance = new(answer.Document);
        return answer.Success;
    }
    private UIDocumentInstanceId Document => TryGetDocumentInstance(out var id) ? id : default;

    public bool TryFindElement(string authoredId, out UIElementId element)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(authoredId);
        var document = Document;
        var answer = Call(UIAbi.UIPresentationCommand.TryFindElement, UIAbi.UICommandFindElement.Size, (b, a) => {
            UIMessageBuilder.U64(a, UIAbi.UICommandFindElement.document_instance, document.Value);
            b.Text(a, UIAbi.UICommandFindElement.authored_id, authoredId);
        });
        element = answer.Element.GetValueOrDefault();
        return answer.Success;
    }
    /// <summary>
    /// The first element of this document <paramref name="selector"/> matches,
    /// in document order. Finding none is refused as an unknown element.
    /// </summary>
    public bool TryFindElement(UISelector selector, out UIElementId element)
    {
        var elements = FindAll(selector);
        element = elements.IsEmpty ? default : elements[0];
        if (elements.IsEmpty) LastCommandError ??= UICommandError.UnknownElement;
        return !elements.IsEmpty;
    }
    /// <summary>
    /// Every element of this document <paramref name="selector"/> matches, in
    /// document order. A selector that matches nothing answers an empty array,
    /// and so does a refused one, which also sets <see cref="LastCommandError"/>.
    /// </summary>
    public ImmutableArray<UIElementId> FindAll(UISelector selector)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(selector.Text, nameof(selector));
        var document = Document;
        var answer = Call(UIAbi.UIPresentationCommand.FindAll, UIAbi.UICommandFindAll.Size, (b, a) => {
            UIMessageBuilder.U64(a, UIAbi.UICommandFindAll.document_instance, document.Value);
            b.Text(a, UIAbi.UICommandFindAll.selector, selector.Text);
        });
        return answer.Elements;
    }
    public bool TryFindCollectionItem(UIElementId view, UICollectionKey key, string authoredId, out UIElementId element)
    {
        ArgumentNullException.ThrowIfNull(authoredId);
        var answer = Call(UIAbi.UIPresentationCommand.TryFindCollectionItem, UIAbi.UICommandFindItem.Size, (b, a) => {
            UIMessageBuilder.Element(a, UIAbi.UICommandFindItem.view, view);
            b.Key(a, UIAbi.UICommandFindItem.key, key);
            b.Text(a, UIAbi.UICommandFindItem.authored_id, authoredId);
        });
        element = answer.Element.GetValueOrDefault();
        return answer.Success;
    }
    public UIStateId ResolveState(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        var answer = Call(UIAbi.UIPresentationCommand.ResolveState, UIAbi.UICommandStateName.Size, (b, a) => b.Text(a, UIAbi.UICommandStateName.name, name));
        if (!answer.Success) throw new InvalidOperationException("Failed to resolve UI custom state");
        return new(answer.State);
    }
    public bool TrySetClass(UIElementId element, string name, bool enabled) =>
        Call(UIAbi.UIPresentationCommand.TrySetClass, UIAbi.UICommandTargetClass.Size, (b, a) => {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetClass.element, element);
            b.Text(a, UIAbi.UICommandTargetClass.@class, name);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetClass.enabled, enabled ? 1u : 0u);
        }).Success;
    /// <summary>
    /// Put <paramref name="text"/> in place of what the text field
    /// <paramref name="element"/> has selected, as typing it would.
    /// </summary>
    public bool TryReplaceSelection(UIElementId element, string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        return Call(UIAbi.UIPresentationCommand.TryReplaceSelection, UIAbi.UICommandTargetText.Size, (b, a) => {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetText.element, element);
            b.Text(a, UIAbi.UICommandTargetText.text, text);
        }).Success;
    }
    public bool TrySetState(UIElementId element, UIStateId state, bool enabled) =>
        Call(UIAbi.UIPresentationCommand.TrySetState, UIAbi.UICommandTargetStateFlag.Size, (_, a) => {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetStateFlag.element, element);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetStateFlag.state, state.Value);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetStateFlag.enabled, enabled ? 1u : 0u);
        }).Success;
    public bool TryGetState(UIElementId element, UIStateId state, out bool enabled)
    {
        var answer = Call(UIAbi.UIPresentationCommand.TryGetState, UIAbi.UICommandTargetState.Size, (_, a) => {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetState.element, element);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetState.state, state.Value);
        });
        enabled = answer.Boolean;
        return answer.Success;
    }
    private bool TryGetControl(UIElementId element, uint property, out UIPropertyValue? value)
    {
        var answer = Call(
            UIAbi.UIPresentationCommand.ReadControlProperty,
            UIAbi.UICommandTargetProperty.Size,
            (_, a) => {
                UIMessageBuilder.Element(a, UIAbi.UICommandTargetProperty.element, element);
                UIMessageBuilder.U32(a, UIAbi.UICommandTargetProperty.property, property);
            });
        value = answer.Property;
        return answer.Success;
    }
    private bool TrySetControl(UIElementId element, uint property, UIPropertyValue value) =>
        Call(UIAbi.UIPresentationCommand.WriteControlProperty, UIAbi.UICommandTargetValue.Size, (b, a) => {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetValue.element, element);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetValue.property, property);
            b.ControlProperty(a, UIAbi.UICommandTargetValue.value, value);
        }).Success;
    private bool TryClearControl(UIElementId element, uint property) =>
        Call(UIAbi.UIPresentationCommand.ClearControlProperty, UIAbi.UICommandTargetProperty.Size, (_, a) => {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetProperty.element, element);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetProperty.property, property);
        }).Success;

    private readonly record struct ListenerEntry(UIElementId? Element, UIListener Callback);

    private static readonly System.Collections.Concurrent.ConcurrentDictionary<UIListenerId, ListenerEntry>
        Listeners = new();
    internal static Action<UIElementId, UIListenerId>? RemoveNativeListenerForTests;

    /// <summary>Register a callback on a live element.</summary>
    public UIListenerId? AddEventListener(
        UIElementId element, UIEventId eventId, UIEventPhase phase, UIListenerOptions options, UIListener listener)
    {
        ArgumentNullException.ThrowIfNull(listener);
        var answer = Call(
            UIAbi.UIPresentationCommand.AddEventListener, UIAbi.UICommandListener.Size, (_, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandListener.element, element);
            UIMessageBuilder.U64(a, UIAbi.UICommandListener.listener, 0);
            UIMessageBuilder.U32(a, UIAbi.UICommandListener.@event, (uint)eventId);
            UIMessageBuilder.U32(a, UIAbi.UICommandListener.phase, (uint)phase);
            UIMessageBuilder.U32(a, UIAbi.UICommandListener.host, UIAbi.UIListenerHostKind.Managed);
            int offset = UIAbi.UICommandListener.options;
            UIMessageBuilder.U32(a, offset + UIAbi.UIListenerOptions.capture, options.Capture ? 1U : 0U);
            UIMessageBuilder.U32(a, offset + UIAbi.UIListenerOptions.passive, options.Passive ? 1U : 0U);
            UIMessageBuilder.U32(a, offset + UIAbi.UIListenerOptions.once, options.Once ? 1U : 0U);
        });
        if (!answer.Success || answer.Listener is not { Value: > 0 } id)
            return null;
        Listeners[id] = new ListenerEntry(element, listener);
        return id;
    }

    internal static void RegisterListenerForTests(
        UIListenerId id, UIListener listener, UIElementId? element = null)
    {
        ArgumentNullException.ThrowIfNull(listener);
        if (id.Value == 0)
            throw new ArgumentOutOfRangeException(nameof(id));
        Listeners[id] = new ListenerEntry(element, listener);
    }

    private static void WriteRemoveEventListener(Span<byte> arguments, UIElementId element, UIListenerId listener)
    {
        UIMessageBuilder.Element(arguments, UIAbi.UICommandListenerId.element, element);
        UIMessageBuilder.U64(arguments, UIAbi.UICommandListenerId.listener, listener.Value);
        UIMessageBuilder.U32(arguments, UIAbi.UICommandListenerId.host, UIAbi.UIListenerHostKind.Managed);
    }

    /// <summary>Remove a listener previously registered on this element.</summary>
    public bool RemoveEventListener(UIElementId element, UIListenerId listener)
    {
        var answer = Call(
            UIAbi.UIPresentationCommand.RemoveEventListener, UIAbi.UICommandListenerId.Size,
            (_, a) => WriteRemoveEventListener(a, element, listener));
        return answer.Success && answer.Boolean && Listeners.TryRemove(listener, out _);
    }

    internal static bool TryGetListener(UIListenerId id, bool once, out UIListener? listener)
    {
        bool found = once ? Listeners.TryRemove(id, out var entry) : Listeners.TryGetValue(id, out entry);
        listener = found ? entry.Callback : null;
        return found;
    }

    internal static void ReleaseGameplayAssembly(System.Runtime.Loader.AssemblyLoadContext context)
    {
        foreach (var entry in Listeners)
        {
            if (GameplayRegistrationOwner.Resolve(entry.Value.Callback) == context &&
                Listeners.TryRemove(entry.Key, out var removed) &&
                removed.Element is { } element)
            {
                ReleaseNativeListener(element, entry.Key);
            }
        }
    }

    private static void ReleaseNativeListener(UIElementId element, UIListenerId listener)
    {
        if (RemoveNativeListenerForTests is { } hook)
        {
            hook(element, listener);
            return;
        }
        TryExecuteCommand(
            UIAbi.UIPresentationCommand.RemoveEventListener, UIAbi.UICommandListenerId.Size,
            (_, a) => WriteRemoveEventListener(a, element, listener),
            out _);
    }

    public UIActionBatch ReadActions(UIActionCursor cursor)
    {
        EnsurePresented();
        return EngineEventDispatcher.ReadUIActions(_canvas.Inner.Bits, cursor);
    }
}
