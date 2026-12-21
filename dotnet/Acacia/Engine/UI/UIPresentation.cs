using System.Collections.Immutable;
using System.Diagnostics.CodeAnalysis;
using System.Numerics;

namespace Acacia.Engine.UI;

public sealed partial class UIPresentation
{
    private readonly Entity _canvas;

    internal UIPresentation(Entity canvas)
    {
        _canvas = canvas;
    }

    public UICommandError? LastCommandError { get; private set; }

    // A canvas is reachable where its world runs, and also from a thread that
    // runs none but presents into it through a proxy the owning thread feeds,
    // such as an editor window's code on the editor session thread.
    private void EnsurePresented()
    {
        if (_canvas.Bits == 0 || NativeMethods.acacia_ui_presentation_canvas_alive(_canvas) == 0)
            throw new InvalidEntityException((uint)(_canvas.Bits & 0xFFFFFFFF));
    }

    private static unsafe UIWire.Result? TryExecuteCommand(
        uint kind,
        int argumentBytes,
        Action<UIMessageBuilder, Span<byte>> write,
        out StatusCode status
    )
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
                (nint)bytes,
                input.Length,
                (nint)(&result),
                (nint)(&length)
            );
        }
        if (status != StatusCode.Ok)
            return null;
        try
        {
            return UIWire.DecodeResult(new ReadOnlySpan<byte>((void*)result, length));
        }
        finally
        {
            NativeMethods.acacia_ui_presentation_result_release(result, length);
        }
    }

    private UIWire.Result Call(uint kind, int argumentBytes, Action<UIMessageBuilder, Span<byte>> write)
    {
        EnsurePresented();
        UIWire.Result answer = TryExecuteCommand(kind, argumentBytes, write, out var status)
            ?? throw new InvalidOperationException(
                NativeErrors.Describe("Failed to execute UI presentation command", status)
            );
        LastCommandError = answer.Error;
        return answer;
    }

    private UIWire.Result Target(uint kind, Element element) =>
        Call(kind, UIAbi.UICommandTarget.Size, (_, a) =>
            UIMessageBuilder.Element(a, UIAbi.UICommandTarget.element, element)
        );

    public bool IsMounted => TryGetDocumentInstance(out _);

    public bool TryGetDocumentInstance(out UIDocumentInstanceId instance)
    {
        var answer = Call(UIAbi.UIPresentationCommand.TryGetDocumentInstance, UIAbi.UICommandCanvas.Size, (_, a) =>
            UIMessageBuilder.U64(a, UIAbi.UICommandCanvas.canvas, _canvas.Bits)
        );
        instance = new(answer.Document);
        return answer.Success;
    }

    private UIDocumentInstanceId Document => TryGetDocumentInstance(out var id) ? id : default;

    public bool TryFindElement(string authoredId, [NotNullWhen(true)] out Element? element)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(authoredId);
        var document = Document;
        var answer = Call(UIAbi.UIPresentationCommand.TryFindElement, UIAbi.UICommandFindElement.Size, (b, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandFindElement.document_instance, document.Value);
            b.Text(a, UIAbi.UICommandFindElement.authored_id, authoredId);
        });
        element = answer.Success ? answer.Element : null;
        return answer.Success && element is not null;
    }

    /// <summary>
    /// The first element of this document <paramref name="selector"/> matches,
    /// in document order. Finding none is refused as an unknown element.
    /// </summary>
    public bool TryFindElement(UISelector selector, [NotNullWhen(true)] out Element? element)
    {
        var elements = FindAll(selector);
        element = elements.IsEmpty ? null : elements[0];
        if (elements.IsEmpty)
            LastCommandError ??= UICommandError.UnknownElement;
        return !elements.IsEmpty;
    }

    /// <summary>
    /// Every element of this document <paramref name="selector"/> matches, in
    /// document order. A selector that matches nothing answers an empty array,
    /// and so does a refused one, which also sets <see cref="LastCommandError"/>.
    /// </summary>
    public ImmutableArray<Element> FindAll(UISelector selector)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(selector.Text, nameof(selector));
        var document = Document;
        var answer = Call(UIAbi.UIPresentationCommand.FindAll, UIAbi.UICommandFindAll.Size, (b, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandFindAll.document_instance, document.Value);
            b.Text(a, UIAbi.UICommandFindAll.selector, selector.Text);
        });
        return answer.Elements;
    }

    public bool TryFindCollectionItem(
        Element view,
        UICollectionKey key,
        string authoredId,
        [NotNullWhen(true)] out Element? element
    )
    {
        ArgumentNullException.ThrowIfNull(authoredId);
        var answer = Call(UIAbi.UIPresentationCommand.TryFindCollectionItem, UIAbi.UICommandFindItem.Size, (b, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandFindItem.view, view);
            b.Key(a, UIAbi.UICommandFindItem.key, key);
            b.Text(a, UIAbi.UICommandFindItem.authored_id, authoredId);
        });
        element = answer.Success ? answer.Element : null;
        return answer.Success && element is not null;
    }

    public UIStateId ResolveState(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        var answer = Call(UIAbi.UIPresentationCommand.ResolveState, UIAbi.UICommandStateName.Size, (b, a) =>
            b.Text(a, UIAbi.UICommandStateName.name, name)
        );
        if (!answer.Success)
            throw new InvalidOperationException("Failed to resolve UI custom state");
        return new(answer.State);
    }

    public bool TrySetClass(Element element, string name, bool enabled) =>
        Call(UIAbi.UIPresentationCommand.TrySetClass, UIAbi.UICommandTargetClass.Size, (b, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetClass.element, element);
            b.Text(a, UIAbi.UICommandTargetClass.@class, name);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetClass.enabled, enabled ? 1u : 0u);
        }).Success;

    /// <summary>
    /// Put <paramref name="text"/> in place of what the text field
    /// <paramref name="element"/> has selected, as typing it would.
    /// </summary>
    public bool TryReplaceSelection(Element element, string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        return Call(UIAbi.UIPresentationCommand.TryReplaceSelection, UIAbi.UICommandTargetText.Size, (b, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetText.element, element);
            b.Text(a, UIAbi.UICommandTargetText.text, text);
        }).Success;
    }

    public bool TrySetState(Element element, UIStateId state, bool enabled) =>
        Call(UIAbi.UIPresentationCommand.TrySetState, UIAbi.UICommandTargetStateFlag.Size, (_, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetStateFlag.element, element);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetStateFlag.state, state.Value);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetStateFlag.enabled, enabled ? 1u : 0u);
        }).Success;

    public bool TryGetState(Element element, UIStateId state, out bool enabled)
    {
        var answer = Call(UIAbi.UIPresentationCommand.TryGetState, UIAbi.UICommandTargetState.Size, (_, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetState.element, element);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetState.state, state.Value);
        });
        enabled = answer.Boolean;
        return answer.Success;
    }

    private bool TryGetControl(Element element, uint property, out UIPropertyValue? value)
    {
        var answer = Call(UIAbi.UIPresentationCommand.ReadControlProperty, UIAbi.UICommandTargetProperty.Size, (_, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetProperty.element, element);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetProperty.property, property);
        });
        value = answer.Property;
        return answer.Success;
    }

    private bool TrySetControl(Element element, uint property, UIPropertyValue value) =>
        Call(UIAbi.UIPresentationCommand.WriteControlProperty, UIAbi.UICommandTargetValue.Size, (b, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetValue.element, element);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetValue.property, property);
            b.ControlProperty(a, UIAbi.UICommandTargetValue.value, value);
        }).Success;

    private bool TryClearControl(Element element, uint property) =>
        Call(UIAbi.UIPresentationCommand.ClearControlProperty, UIAbi.UICommandTargetProperty.Size, (_, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetProperty.element, element);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetProperty.property, property);
        }).Success;

    /// <summary>
    /// Register a callback on a live element for the lowercase DOM event name
    /// <paramref name="eventType"/> (for example <c>"click"</c> or <c>"keydown"</c>).
    /// The listener's slot on the element holds the callback until the listener
    /// is removed, its <c>once</c> delivery runs, or its element leaves the document.
    /// </summary>
    public UIListenerId? AddEventListener(
        Element element,
        string eventType,
        UIListenerOptions options,
        UIListener listener
    )
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(eventType);
        ArgumentNullException.ThrowIfNull(listener);
        ulong handle = MarshalHelper.AllocTarget(listener);
        UIWire.Result answer;
        try
        {
            answer = Call(UIAbi.UIPresentationCommand.AddEventListener, UIAbi.UICommandListener.Size, (b, a) =>
            {
                UIMessageBuilder.Element(a, UIAbi.UICommandListener.element, element);
                UIMessageBuilder.U64(a, UIAbi.UICommandListener.callback, handle);
                b.Text(a, UIAbi.UICommandListener.event_type, eventType);
                int offset = UIAbi.UICommandListener.options;
                UIMessageBuilder.U32(a, offset + UIAbi.UIListenerOptions.capture, options.Capture ? 1U : 0U);
                UIMessageBuilder.U32(a, offset + UIAbi.UIListenerOptions.passive, options.Passive ? 1U : 0U);
                UIMessageBuilder.U32(a, offset + UIAbi.UIListenerOptions.once, options.Once ? 1U : 0U);
            });
        }
        catch
        {
            MarshalHelper.Free(handle);
            throw;
        }
        // The slot owns the handle only when the listener was installed.
        if (answer.Success && answer.Listener is { Value: > 0 } id)
            return id;
        MarshalHelper.Free(handle);
        return null;
    }

    /// <summary>Remove a listener previously registered on this element.</summary>
    public bool RemoveEventListener(Element element, UIListenerId listener)
    {
        var answer = Call(UIAbi.UIPresentationCommand.RemoveEventListener, UIAbi.UICommandListenerId.Size, (_, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandListenerId.element, element);
            UIMessageBuilder.U64(a, UIAbi.UICommandListenerId.listener, listener.Value);
        });
        return answer.Success && answer.Boolean;
    }

    public bool TryGetBinding(UIBindingId binding, out UIValue value)
    {
        var document = Document;
        var answer = Call(UIAbi.UIPresentationCommand.TryGetBinding, UIAbi.UICommandBinding.Size, (_, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandBinding.document_instance, document.Value);
            UIMessageBuilder.U32(a, UIAbi.UICommandBinding.binding, binding.Value);
        });
        value = answer.Value;
        return answer.Success;
    }

    public bool TrySetBinding(UIBindingId binding, UIValue value)
    {
        var document = Document;
        return Call(UIAbi.UIPresentationCommand.TrySetBinding, UIAbi.UICommandBindingValue.Size, (b, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandBindingValue.document_instance, document.Value);
            UIMessageBuilder.U32(a, UIAbi.UICommandBindingValue.binding, binding.Value);
            b.Value(a, UIAbi.UICommandBindingValue.value, value);
        }).Success;
    }

    public bool ApplyBindings(IReadOnlyList<UIBindingWrite> updates)
    {
        ArgumentNullException.ThrowIfNull(updates);
        var document = Document;
        return Call(UIAbi.UIPresentationCommand.ApplyBindings, UIAbi.UICommandBindingUpdates.Size, (b, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandBindingUpdates.document_instance, document.Value);
            byte[] values = new byte[checked(updates.Count * UIAbi.UIBindingUpdate.Size)];
            for (int i = 0; i < updates.Count; i++)
            {
                int at = i * UIAbi.UIBindingUpdate.Size;
                UIMessageBuilder.U32(values, at + UIAbi.UIBindingUpdate.binding, updates[i].Binding.Value);
                b.Value(values, at + UIAbi.UIBindingUpdate.value, updates[i].Value);
            }
            UIMessageBuilder.U32(a, UIAbi.UICommandBindingUpdates.updates, b.Push(values, UIAbi.UIBindingUpdate.Align));
            UIMessageBuilder.U32(a, UIAbi.UICommandBindingUpdates.updates + 4, (uint)updates.Count);
        }).Success;
    }

    public bool TryFocusCollectionItem(
        Element view,
        UICollectionKey key,
        string localId,
        [NotNullWhen(true)] out Element? element
    )
    {
        ArgumentNullException.ThrowIfNull(localId);
        var answer = Call(
            UIAbi.UIPresentationCommand.TryFocusCollectionItem,
            UIAbi.UICommandCollectionFocus.Size,
            (b, a) =>
            {
                UIMessageBuilder.Element(a, UIAbi.UICommandCollectionFocus.element, view);
                b.Key(a, UIAbi.UICommandCollectionFocus.key, key);
                b.Text(a, UIAbi.UICommandCollectionFocus.local_id, localId);
            }
        );
        element = answer.Success ? answer.Element : null;
        return answer.Success && element is not null;
    }

    public bool TryGetCollectionCount(UICollectionId collection, out long count)
    {
        var document = Document;
        var answer = Call(UIAbi.UIPresentationCommand.TryGetCollectionCount, UIAbi.UICommandCollection.Size, (_, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandCollection.document_instance, document.Value);
            UIMessageBuilder.U32(a, UIAbi.UICommandCollection.collection, collection.Value);
        });
        count = answer.Value is UIValue.Integer value ? value.Value : 0;
        return answer.Success;
    }

    public bool ReplaceCollection(UICollectionId collection, IReadOnlyList<UICollectionRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        var document = Document;
        return Call(UIAbi.UIPresentationCommand.ReplaceCollection, UIAbi.UICommandCollectionRecords.Size, (b, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandCollectionRecords.document_instance, document.Value);
            UIMessageBuilder.U32(a, UIAbi.UICommandCollectionRecords.collection, collection.Value);
            byte[] values = new byte[checked(records.Count * UIAbi.UICollectionRecord.Size)];
            for (int i = 0; i < records.Count; i++)
                b.Record(values, i * UIAbi.UICollectionRecord.Size, records[i]);
            UIMessageBuilder.U32(
                a,
                UIAbi.UICommandCollectionRecords.records,
                b.Push(values, UIAbi.UICollectionRecord.Align)
            );
            UIMessageBuilder.U32(a, UIAbi.UICommandCollectionRecords.records + 4, (uint)records.Count);
        }).Success;
    }

    public bool ApplyCollectionDiff(UICollectionId collection, IReadOnlyList<UICollectionChange> changes)
    {
        ArgumentNullException.ThrowIfNull(changes);
        var document = Document;
        return Call(UIAbi.UIPresentationCommand.ApplyCollectionDiff, UIAbi.UICommandCollectionChanges.Size, (b, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandCollectionChanges.document_instance, document.Value);
            UIMessageBuilder.U32(a, UIAbi.UICommandCollectionChanges.collection, collection.Value);
            byte[] values = new byte[checked(changes.Count * UIAbi.UICollectionChange.Size)];
            for (int i = 0; i < changes.Count; i++)
                b.Change(values, i * UIAbi.UICollectionChange.Size, changes[i]);
            UIMessageBuilder.U32(
                a,
                UIAbi.UICommandCollectionChanges.changes,
                b.Push(values, UIAbi.UICollectionChange.Align)
            );
            UIMessageBuilder.U32(a, UIAbi.UICommandCollectionChanges.changes + 4, (uint)changes.Count);
        }).Success;
    }

    /// <summary>
    /// Replace everything the <c>canvas</c> element <paramref name="element"/> draws with
    /// <paramref name="items"/>. Shapes paint in order and text paints over them; the element keeps
    /// the list until the next replacement, and an empty list draws nothing.
    /// </summary>
    internal bool ReplaceDrawList(Element element, IReadOnlyList<UIDrawItem> items)
    {
        ArgumentNullException.ThrowIfNull(items);
        return Call(UIAbi.UIPresentationCommand.ReplaceDrawList, UIAbi.UICommandDrawList.Size, (b, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandDrawList.element, element);
            byte[] records = new byte[checked(items.Count * UIAbi.UIDrawRecord.Size)];
            for (int i = 0; i < items.Count; i++)
                items[i].Write(b, records, i * UIAbi.UIDrawRecord.Size);
            UIMessageBuilder.U32(a, UIAbi.UICommandDrawList.records, b.Push(records, UIAbi.UIDrawRecord.Align));
            UIMessageBuilder.U32(a, UIAbi.UICommandDrawList.records + 4, (uint)items.Count);
        }).Success;
    }

    public bool TryFocus(Element element) => Target(UIAbi.UIPresentationCommand.TryFocus, element).Success;

    public bool ClearFocus(ulong window) =>
        Call(UIAbi.UIPresentationCommand.ClearFocus, UIAbi.UICommandWindow.Size, (_, a) =>
            UIMessageBuilder.U64(a, UIAbi.UICommandWindow.window, window)
        ).Success;

    public bool MoveFocus(ulong window, UIFocusDirection direction, out Element? focused)
    {
        EnumGuards.ThrowIfUndefined(direction, nameof(direction));
        var answer = Call(UIAbi.UIPresentationCommand.MoveFocus, UIAbi.UICommandWindowDirection.Size, (_, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandWindowDirection.window, window);
            UIMessageBuilder.U32(a, UIAbi.UICommandWindowDirection.direction, (uint)direction);
        });
        focused = answer.Element;
        return answer.Success;
    }

    public bool TryOpenPopup(Element popup, Element? anchor = null) =>
        Call(UIAbi.UIPresentationCommand.TryOpenPopup, UIAbi.UICommandPopupAnchor.Size, (_, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandPopupAnchor.popup, popup);
            UIMessageBuilder.OptionalElement(a, UIAbi.UICommandPopupAnchor.anchor, anchor);
        }).Success;

    public bool TryOpenModal(Element popup, Element? anchor = null) =>
        Call(UIAbi.UIPresentationCommand.TryOpenModal, UIAbi.UICommandPopupAnchor.Size, (_, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandPopupAnchor.popup, popup);
            UIMessageBuilder.OptionalElement(a, UIAbi.UICommandPopupAnchor.anchor, anchor);
        }).Success;

    public bool TryClosePopup(Element popup) => Target(UIAbi.UIPresentationCommand.TryClosePopup, popup).Success;

    public UIPresentationHit HitTestWindow(ulong window, Vector2 position)
    {
        var answer = Call(UIAbi.UIPresentationCommand.HitTestWindow, UIAbi.UICommandHitTest.Size, (_, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandHitTest.window, window);
            UIMessageBuilder.F32(a, UIAbi.UICommandHitTest.window_x, position.X);
            UIMessageBuilder.F32(a, UIAbi.UICommandHitTest.window_y, position.Y);
        });
        if (!answer.Success)
            throw new InvalidOperationException("UI window is not mounted");
        return answer.Hit;
    }

    public bool TryScrollIntoView(
        Element element,
        UIScrollAlignment block = UIScrollAlignment.Nearest,
        UIScrollAlignment inline = UIScrollAlignment.Nearest
    ) => Call(UIAbi.UIPresentationCommand.TryScrollIntoView, UIAbi.UICommandTargetScroll.Size, (_, a) =>
        {
            EnumGuards.ThrowIfUndefined(block, nameof(block));
            EnumGuards.ThrowIfUndefined(inline, nameof(inline));
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetScroll.element, element);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetScroll.block, (uint)block);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetScroll.inline, (uint)inline);
        }).Success;

    public bool TryGetTreeExpanded(Element tree, UICollectionKey key, out bool expanded)
    {
        var answer = Call(
            UIAbi.UIPresentationCommand.TryGetTreeExpanded,
            UIAbi.UICommandTreeKey.Size,
            (builder, arguments) =>
            {
                UIMessageBuilder.Element(arguments, UIAbi.UICommandTreeKey.element, tree);
                builder.Key(arguments, UIAbi.UICommandTreeKey.key, key);
            }
        );
        expanded = answer.Boolean;
        return answer.Success;
    }

    public bool TrySetTreeExpanded(Element tree, UICollectionKey key, bool expanded) =>
        Call(UIAbi.UIPresentationCommand.TrySetTreeExpanded, UIAbi.UICommandTreeKeyFlag.Size, (builder, arguments) =>
        {
            UIMessageBuilder.Element(arguments, UIAbi.UICommandTreeKeyFlag.element, tree);
            builder.Key(arguments, UIAbi.UICommandTreeKeyFlag.key, key);
            UIMessageBuilder.U32(arguments, UIAbi.UICommandTreeKeyFlag.expanded, expanded ? 1u : 0u);
        }).Success;
}
