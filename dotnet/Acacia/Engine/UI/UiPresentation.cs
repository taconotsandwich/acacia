using System.Buffers;
using System.Collections.Immutable;
using System.Numerics;
namespace Acacia.Engine.UI;

public readonly record struct UiActionId(uint Value)
{
    public static UiActionId None => default;
    public bool IsNone => Value == 0;
    public static UiActionId From(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        uint hash = 0x811c9dc5u;
        foreach (byte value in System.Text.Encoding.UTF8.GetBytes(name)) { hash ^= value; hash *= 0x01000193u; }
        return new(hash == 0 ? 1 : hash);
    }
}

public readonly record struct UiPresentationHit(ulong Window, UiElementId? Element, Vector2 Position, Vector2 Local)
{
    public bool Hit => Element.HasValue;
}

/// <summary>
/// A CSS selector list, such as <c>"#title"</c> or <c>".row > label"</c>, that
/// names elements by what they are rather than by one authored id.
/// </summary>
public readonly record struct UiSelector(string Text);

public sealed partial class UiPresentation
{
    private readonly EntityRef _canvas;
    internal UiPresentation(EntityRef canvas) { _canvas = canvas; }

    public UiCommandError? LastCommandError { get; private set; }

    // A canvas is reachable where its world runs, and also from a thread that
    // runs none but presents into it through a proxy the owning thread feeds,
    // such as an editor window's code on the editor session thread.
    private void EnsurePresented()
    {
        if (_canvas.Inner.Bits == 0 || NativeMethods.acacia_ui_presentation_canvas_alive(_canvas.Inner) == 0)
            throw new InvalidEntityException((uint)(_canvas.Inner.Bits & 0xFFFFFFFF));
    }

    private unsafe UiWire.Result Call(uint kind, int argumentBytes, Action<UiMessageBuilder, Span<byte>> write)
    {
        EnsurePresented();
        using var builder = new UiMessageBuilder();
        Span<byte> arguments = stackalloc byte[argumentBytes];
        arguments.Clear();
        UiMessageBuilder.U64(arguments, 0, 1);
        write(builder, arguments);
        ReadOnlySpan<byte> input = builder.Finish(kind, arguments);
        nint result = 0;
        int length = 0;
        fixed (byte* bytes = input)
        {
            StatusCode status = NativeMethods.acacia_ui_presentation_execute((nint)bytes, input.Length, (nint)(&result), (nint)(&length));
            if (status != StatusCode.Ok) throw new InvalidOperationException(NativeErrors.Describe("Failed to execute UI presentation command", status));
        }
        try
        {
            var answer = UiWire.DecodeResult(new ReadOnlySpan<byte>((void*)result, length));
            LastCommandError = answer.Error;
            return answer;
        }
        finally { NativeMethods.acacia_ui_presentation_result_release(result, length); }
    }

    private UiWire.Result Target(uint kind, UiElementId element) =>
        Call(kind, UiAbi.UiCommandTarget.Size, (_, a) => UiMessageBuilder.Element(a, UiAbi.UiCommandTarget.element, element));

    public bool IsMounted => TryGetDocumentInstance(out _);
    public bool TryGetDocumentInstance(out UiDocumentInstanceId instance)
    {
        var answer = Call(UiAbi.UiPresentationCommand.TryGetDocumentInstance, UiAbi.UiCommandCanvas.Size,
            (_, a) => UiMessageBuilder.U64(a, UiAbi.UiCommandCanvas.canvas, _canvas.Inner.Bits));
        instance = new(answer.Document);
        return answer.Success;
    }
    private UiDocumentInstanceId Document => TryGetDocumentInstance(out var id) ? id : default;

    public bool TryFindElement(string authoredId, out UiElementId element)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(authoredId);
        var document = Document;
        var answer = Call(UiAbi.UiPresentationCommand.TryFindElement, UiAbi.UiCommandFindElement.Size, (b, a) => {
            UiMessageBuilder.U64(a, UiAbi.UiCommandFindElement.document_instance, document.Value);
            b.Text(a, UiAbi.UiCommandFindElement.authored_id, authoredId);
        });
        element = answer.Element.GetValueOrDefault();
        return answer.Success;
    }
    /// <summary>
    /// The first element of this document <paramref name="selector"/> matches,
    /// in document order. Finding none is refused as an unknown element.
    /// </summary>
    public bool TryFindElement(UiSelector selector, out UiElementId element)
    {
        var elements = FindAll(selector);
        element = elements.IsEmpty ? default : elements[0];
        if (elements.IsEmpty) LastCommandError ??= UiCommandError.UnknownElement;
        return !elements.IsEmpty;
    }
    /// <summary>
    /// Every element of this document <paramref name="selector"/> matches, in
    /// document order. A selector that matches nothing answers an empty array,
    /// and so does a refused one, which also sets <see cref="LastCommandError"/>.
    /// </summary>
    public ImmutableArray<UiElementId> FindAll(UiSelector selector)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(selector.Text, nameof(selector));
        var document = Document;
        var answer = Call(UiAbi.UiPresentationCommand.FindAll, UiAbi.UiCommandFindAll.Size, (b, a) => {
            UiMessageBuilder.U64(a, UiAbi.UiCommandFindAll.document_instance, document.Value);
            b.Text(a, UiAbi.UiCommandFindAll.selector, selector.Text);
        });
        return answer.Elements;
    }
    public bool TryFindCollectionItem(UiElementId view, UiCollectionKey key, string authoredId, out UiElementId element)
    {
        ArgumentNullException.ThrowIfNull(authoredId);
        var answer = Call(UiAbi.UiPresentationCommand.TryFindCollectionItem, UiAbi.UiCommandFindItem.Size, (b, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandFindItem.view, view);
            b.Key(a, UiAbi.UiCommandFindItem.key, key);
            b.Text(a, UiAbi.UiCommandFindItem.authored_id, authoredId);
        });
        element = answer.Element.GetValueOrDefault();
        return answer.Success;
    }
    public UiStateId ResolveState(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        var answer = Call(UiAbi.UiPresentationCommand.ResolveState, UiAbi.UiCommandStateName.Size, (b, a) => b.Text(a, UiAbi.UiCommandStateName.name, name));
        if (!answer.Success) throw new InvalidOperationException("Failed to resolve UI custom state");
        return new(answer.State);
    }
    public bool TrySetClass(UiElementId element, string name, bool enabled) =>
        Call(UiAbi.UiPresentationCommand.TrySetClass, UiAbi.UiCommandTargetClass.Size, (b, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetClass.element, element);
            b.Text(a, UiAbi.UiCommandTargetClass.@class, name);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetClass.enabled, enabled ? 1u : 0u);
        }).Success;
    /// <summary>
    /// Put <paramref name="text"/> in place of what the text field
    /// <paramref name="element"/> has selected, as typing it would.
    /// </summary>
    public bool TryReplaceSelection(UiElementId element, string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        return Call(UiAbi.UiPresentationCommand.TryReplaceSelection, UiAbi.UiCommandTargetText.Size, (b, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetText.element, element);
            b.Text(a, UiAbi.UiCommandTargetText.text, text);
        }).Success;
    }
    public bool TrySetState(UiElementId element, UiStateId state, bool enabled) =>
        Call(UiAbi.UiPresentationCommand.TrySetState, UiAbi.UiCommandTargetStateFlag.Size, (_, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetStateFlag.element, element);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetStateFlag.state, state.Value);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetStateFlag.enabled, enabled ? 1u : 0u);
        }).Success;
    public bool TryGetState(UiElementId element, UiStateId state, out bool enabled)
    {
        var answer = Call(UiAbi.UiPresentationCommand.TryGetState, UiAbi.UiCommandTargetState.Size, (_, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetState.element, element);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetState.state, state.Value);
        });
        enabled = answer.Boolean;
        return answer.Success;
    }
    private bool TryGetControl(UiElementId element, uint property, out UiPropertyValue? value)
    {
        var answer = Call(
            UiAbi.UiPresentationCommand.ReadControlProperty,
            UiAbi.UiCommandTargetProperty.Size,
            (_, a) => {
                UiMessageBuilder.Element(a, UiAbi.UiCommandTargetProperty.element, element);
                UiMessageBuilder.U32(a, UiAbi.UiCommandTargetProperty.property, property);
            });
        value = answer.Property;
        return answer.Success;
    }
    private bool TrySetControl(UiElementId element, uint property, UiPropertyValue value) =>
        Call(UiAbi.UiPresentationCommand.WriteControlProperty, UiAbi.UiCommandTargetValue.Size, (b, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetValue.element, element);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetValue.property, property);
            b.ControlProperty(a, UiAbi.UiCommandTargetValue.value, value);
        }).Success;
    private bool TryClearControl(UiElementId element, uint property) =>
        Call(UiAbi.UiPresentationCommand.ClearControlProperty, UiAbi.UiCommandTargetProperty.Size, (_, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetProperty.element, element);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetProperty.property, property);
        }).Success;

    private readonly record struct ListenerEntry(UiElementId? Element, UiListener Callback);

    private static readonly System.Collections.Concurrent.ConcurrentDictionary<UiListenerId, ListenerEntry>
        Listeners = new();
    internal static Action<UiElementId, UiListenerId>? RemoveNativeListenerForTests;

    /// <summary>Register a callback on a live element.</summary>
    public UiListenerId? AddEventListener(
        UiElementId element, UiEventId eventId, UiEventPhase phase, UiListenerOptions options, UiListener listener)
    {
        ArgumentNullException.ThrowIfNull(listener);
        var answer = Call(
            UiAbi.UiPresentationCommand.AddEventListener, UiAbi.UiCommandListener.Size, (_, a) =>
        {
            UiMessageBuilder.Element(a, UiAbi.UiCommandListener.element, element);
            UiMessageBuilder.U64(a, UiAbi.UiCommandListener.listener, 0);
            UiMessageBuilder.U32(a, UiAbi.UiCommandListener.@event, (uint)eventId);
            UiMessageBuilder.U32(a, UiAbi.UiCommandListener.phase, (uint)phase);
            UiMessageBuilder.U32(a, UiAbi.UiCommandListener.host, UiAbi.UiListenerHostKind.Managed);
            int offset = UiAbi.UiCommandListener.options;
            UiMessageBuilder.U32(a, offset + UiAbi.UiListenerOptions.capture, options.Capture ? 1U : 0U);
            UiMessageBuilder.U32(a, offset + UiAbi.UiListenerOptions.passive, options.Passive ? 1U : 0U);
            UiMessageBuilder.U32(a, offset + UiAbi.UiListenerOptions.once, options.Once ? 1U : 0U);
        });
        if (!answer.Success || answer.Listener is not { Value: > 0 } id)
            return null;
        Listeners[id] = new ListenerEntry(element, listener);
        return id;
    }

    internal static void RegisterListenerForTests(
        UiListenerId id, UiListener listener, UiElementId? element = null)
    {
        ArgumentNullException.ThrowIfNull(listener);
        if (id.Value == 0)
            throw new ArgumentOutOfRangeException(nameof(id));
        Listeners[id] = new ListenerEntry(element, listener);
    }

    /// <summary>Remove a listener previously registered on this element.</summary>
    public bool RemoveEventListener(UiElementId element, UiListenerId listener)
    {
        var answer = Call(UiAbi.UiPresentationCommand.RemoveEventListener, UiAbi.UiCommandListenerId.Size, (_, a) =>
        {
            UiMessageBuilder.Element(a, UiAbi.UiCommandListenerId.element, element);
            UiMessageBuilder.U64(a, UiAbi.UiCommandListenerId.listener, listener.Value);
            UiMessageBuilder.U32(a, UiAbi.UiCommandListenerId.host, UiAbi.UiListenerHostKind.Managed);
        });
        return answer.Success && answer.Boolean && Listeners.TryRemove(listener, out _);
    }

    internal static bool TryGetListener(UiListenerId id, bool once, out UiListener? listener)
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

    private static unsafe void ReleaseNativeListener(UiElementId element, UiListenerId listener)
    {
        if (RemoveNativeListenerForTests is { } hook)
        {
            hook(element, listener);
            return;
        }
        using var builder = new UiMessageBuilder();
        Span<byte> arguments = stackalloc byte[UiAbi.UiCommandListenerId.Size];
        arguments.Clear();
        UiMessageBuilder.U64(arguments, 0, 1);
        UiMessageBuilder.Element(arguments, UiAbi.UiCommandListenerId.element, element);
        UiMessageBuilder.U64(arguments, UiAbi.UiCommandListenerId.listener, listener.Value);
        UiMessageBuilder.U32(arguments, UiAbi.UiCommandListenerId.host, UiAbi.UiListenerHostKind.Managed);
        ReadOnlySpan<byte> input = builder.Finish(UiAbi.UiPresentationCommand.RemoveEventListener, arguments);
        nint result = 0;
        int length = 0;
        fixed (byte* bytes = input)
        {
            StatusCode status = NativeMethods.acacia_ui_presentation_execute(
                (nint)bytes, input.Length, (nint)(&result), (nint)(&length));
            if (status == StatusCode.Ok)
                NativeMethods.acacia_ui_presentation_result_release(result, length);
        }
    }

    public UiActionBatch ReadActions(UiActionCursor cursor)
    {
        EnsurePresented();
        return EngineEventDispatcher.ReadUiActions(_canvas.Inner.Bits, cursor);
    }
}
