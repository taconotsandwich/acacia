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
    /// <summary>
    /// Read <paramref name="property"/> of <paramref name="element"/>. A
    /// property that may hold nothing and does reads as <c>null</c>.
    /// </summary>
    public bool TryGet(UiElementId element, UiPropertyId property, out UiPropertyValue? value)
    {
        var answer = Call(UiAbi.UiPresentationCommand.TryGet, UiAbi.UiCommandTargetProperty.Size, (_, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetProperty.element, element);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetProperty.property, (uint)property);
        });
        value = answer.Property;
        return answer.Success;
    }
    /// <summary>Write <paramref name="property"/> of <paramref name="element"/>.</summary>
    public bool TrySet(UiElementId element, UiPropertyId property, UiPropertyValue value) =>
        Call(UiAbi.UiPresentationCommand.TrySet, UiAbi.UiCommandTargetValue.Size, (b, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetValue.element, element);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetValue.property, (uint)property);
            b.Style(a, UiAbi.UiCommandTargetValue.value, value);
        }).Success;
    /// <summary>
    /// Take back what a script wrote to <paramref name="property"/>: a style
    /// returns to what the stylesheet says, a selection holds nothing.
    /// </summary>
    public bool TryClear(UiElementId element, UiPropertyId property) =>
        Call(UiAbi.UiPresentationCommand.TryClear, UiAbi.UiCommandTargetProperty.Size, (_, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetProperty.element, element);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetProperty.property, (uint)property);
        }).Success;

    /// <summary>
    /// Read a custom material property on <paramref name="element"/>. Returns
    /// <see cref="UiValue.None.Instance"/> when no override or loaded material default exists.
    /// </summary>
    public bool TryGetMaterialProperty(UiElementId element, string property, out UiValue value)
    {
        ArgumentException.ThrowIfNullOrEmpty(property);
        var answer = Call(
            UiAbi.UiPresentationCommand.TryGetMaterialProperty,
            UiAbi.UiCommandTargetMaterialProperty.Size,
            (b, a) => {
                UiMessageBuilder.Element(a, UiAbi.UiCommandTargetMaterialProperty.element, element);
                b.Text(a, UiAbi.UiCommandTargetMaterialProperty.property, property);
            });
        value = answer.Value;
        return answer.Success;
    }

    /// <summary>Write a custom material property override on <paramref name="element"/>.</summary>
    public bool TrySetMaterialProperty(UiElementId element, string property, UiValue value)
    {
        ArgumentException.ThrowIfNullOrEmpty(property);
        return Call(
            UiAbi.UiPresentationCommand.TrySetMaterialProperty,
            UiAbi.UiCommandTargetMaterialValue.Size,
            (b, a) => {
                UiMessageBuilder.Element(a, UiAbi.UiCommandTargetMaterialValue.element, element);
                b.Text(a, UiAbi.UiCommandTargetMaterialValue.property, property);
                b.Value(a, UiAbi.UiCommandTargetMaterialValue.value, value);
            }).Success;
    }

    /// <summary>Clear a custom material property override on <paramref name="element"/>.</summary>
    public bool TryClearMaterialProperty(UiElementId element, string property)
    {
        ArgumentException.ThrowIfNullOrEmpty(property);
        return Call(
            UiAbi.UiPresentationCommand.TryClearMaterialProperty,
            UiAbi.UiCommandTargetMaterialProperty.Size,
            (b, a) => {
                UiMessageBuilder.Element(a, UiAbi.UiCommandTargetMaterialProperty.element, element);
                b.Text(a, UiAbi.UiCommandTargetMaterialProperty.property, property);
            }).Success;
    }

    public UiActionBatch ReadActions(UiActionCursor cursor)
    {
        EnsurePresented();
        return EngineEventDispatcher.ReadUiActions(_canvas.Inner.Bits, cursor);
    }
}
