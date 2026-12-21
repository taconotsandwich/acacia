namespace Acacia.Engine.UI;

/// <summary>Thin DOM document view over one mounted <see cref="UICanvas"/> entity.</summary>
public sealed class Document
{
    private readonly Entity _canvas;

    internal Document(Entity canvas) => _canvas = canvas;

    /// <summary>Canvas entity this document addresses.</summary>
    public Entity Canvas => _canvas;

    /// <summary>Whether this canvas currently has a mounted UI document.</summary>
    public unsafe bool IsMounted
    {
        get
        {
            byte mounted = 0;
            StatusCode status = NativeMethods.acacia_ui_document_is_mounted(_canvas, (IntPtr)(&mounted));
            UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to query UI document mount state");
            return mounted != 0;
        }
    }

    /// <summary>Identity of the mounted document instance, when mounted.</summary>
    public unsafe UIDocumentInstanceId? DocumentInstance
    {
        get
        {
            ulong raw = 0;
            StatusCode status = NativeMethods.acacia_ui_document_get_instance(_canvas, (IntPtr)(&raw));
            UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to read UI document instance");
            return raw == 0 ? null : new UIDocumentInstanceId(raw);
        }
    }

    /// <summary>Root element of the mounted document, when mounted.</summary>
    public unsafe Element? Root
    {
        get
        {
            Entity root = default;
            StatusCode status = NativeMethods.acacia_ui_document_root(_canvas, (IntPtr)(&root));
            UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to read UI document root");
            return root.Bits == 0 ? null : new Element(_canvas, root);
        }
    }

    /// <summary>Currently focused element on this document (or inside a canvas mounted within it), if any.</summary>
    public unsafe Element? ActiveElement
    {
        get
        {
            Entity active = default;
            StatusCode status = NativeMethods.acacia_ui_document_active_element(_canvas, (IntPtr)(&active));
            UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to read UI active element");
            return active.Bits == 0 ? null : new Element(_canvas, active);
        }
    }

    /// <summary>Wrap a live element entity belonging to this document.</summary>
    public unsafe Element? GetElement(Entity entity)
    {
        if (entity.Bits == 0)
            return null;
        byte valid = 0;
        StatusCode status = NativeMethods.acacia_ui_document_get_element(_canvas, entity, (IntPtr)(&valid));
        UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to resolve UI element");
        return valid == 0 ? null : new Element(_canvas, entity);
    }

    /// <summary>First live element matching CSS selector <paramref name="selector"/>.</summary>
    public unsafe Element? QuerySelector(string selector)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(selector, nameof(selector));
        Entity found = default;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_document_query_selector(
                _canvas,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&found)
            );
            UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to query UI selector");
        }
        return found.Bits == 0 ? null : new Element(_canvas, found);
    }

    /// <summary>All live elements matching CSS selector <paramref name="selector"/> in document order.</summary>
    public unsafe Element[] QuerySelectorAll(string selector)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(selector, nameof(selector));
        fixed (byte* ptr = bytes)
        {
            IntPtr selPtr = (IntPtr)ptr;
            int selLen = bytes.Length;
            Entity canvas = _canvas;
            return UIDomInterop.ReadElements(
                canvas,
                canvas,
                "Failed to query UI selector matches",
                (outPtr, outCap, outCount) =>
                    NativeMethods.acacia_ui_document_query_selector_all(
                        canvas,
                        selPtr,
                        selLen,
                        outPtr,
                        outCap,
                        outCount
                    )
            );
        }
    }

    /// <summary>Element matching <paramref name="id"/> (<c>acacia-id</c> or HTML <c>id</c>).</summary>
    public unsafe Element? GetElementById(string id)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(id, nameof(id));
        Entity found = default;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_document_get_element_by_id(
                _canvas,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&found)
            );
            UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to look up UI element by id");
        }
        return found.Bits == 0 ? null : new Element(_canvas, found);
    }

    /// <summary>
    /// Topmost live element at logical window coordinates (<paramref name="x"/>, <paramref name="y"/>).
    /// </summary>
    public unsafe Element? ElementFromPoint(float x, float y)
    {
        if (!float.IsFinite(x) || !float.IsFinite(y))
            return null;
        Entity found = default;
        StatusCode status = NativeMethods.acacia_ui_document_element_from_point(_canvas, x, y, (IntPtr)(&found));
        UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to hit-test UI document");
        return found.Bits == 0 ? null : new Element(_canvas, found);
    }

    /// <summary>Create a detached UI element of tag <paramref name="tagName"/> owned by this document.</summary>
    public unsafe Element CreateElement(string tagName)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(tagName, nameof(tagName));
        Entity created = default;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_document_create_element(
                _canvas,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&created)
            );
            UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to create UI element");
        }
        return new Element(_canvas, created);
    }

    /// <summary>Intern a CSS custom state name for <c>:state(...)</c> matching.</summary>
    public unsafe UIStateId? ResolveState(string name)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(name, nameof(name));
        uint id = 0;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_document_resolve_state(
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&id)
            );
            UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to resolve UI custom state");
        }
        return id == 0 ? null : new UIStateId(id);
    }

    /// <summary>Read the last committed value of binding slot <paramref name="binding"/>.</summary>
    public UIValue? GetBinding(UIBindingId binding)
    {
        Entity canvas = _canvas;
        uint bindingId = binding.Value;
        byte[]? bytes = UIDomInterop.ReadOptionalBytes(
            canvas,
            "Failed to read UI binding",
            (hasVal, outPtr, outCap, outLen) =>
                NativeMethods.acacia_ui_binding_get(canvas, bindingId, hasVal, outPtr, outCap, outLen)
        );
        return bytes is null ? null : UIValueCodec.DecodeValue(bytes);
    }

    /// <summary>Write <paramref name="value"/> into binding slot <paramref name="binding"/>.</summary>
    public unsafe bool SetBinding(UIBindingId binding, UIValue value)
    {
        byte[] encoded = UIValueCodec.EncodeValue(value);
        byte changed = 0;
        fixed (byte* ptr = encoded)
        {
            StatusCode status = NativeMethods.acacia_ui_binding_set(
                _canvas,
                binding.Value,
                (IntPtr)ptr,
                encoded.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to write UI binding");
        }
        return changed != 0;
    }

    /// <summary>Apply a transactional batch of binding writes.</summary>
    public unsafe bool ApplyBindings(ReadOnlySpan<UIBindingWrite> updates)
    {
        byte[] encoded = UIValueCodec.EncodeBindingWrites(updates);
        byte changed = 0;
        fixed (byte* ptr = encoded)
        {
            StatusCode status = NativeMethods.acacia_ui_binding_apply(
                _canvas,
                (IntPtr)ptr,
                encoded.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to apply UI binding batch");
        }
        return changed != 0;
    }

    /// <summary>Number of records currently stored in <paramref name="collection"/>.</summary>
    public unsafe int GetCollectionCount(UICollectionId collection)
    {
        uint count = 0;
        StatusCode status = NativeMethods.acacia_ui_collection_get_count(_canvas, collection.Value, (IntPtr)(&count));
        UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to read UI collection count");
        return checked((int)count);
    }

    /// <summary>Replace all records in <paramref name="collection"/>.</summary>
    public unsafe bool ReplaceCollection(UICollectionId collection, ReadOnlySpan<UICollectionRecord> records)
    {
        byte[] encoded = UIValueCodec.EncodeCollectionRecords(records);
        byte changed = 0;
        fixed (byte* ptr = encoded)
        {
            StatusCode status = NativeMethods.acacia_ui_collection_replace(
                _canvas,
                collection.Value,
                (IntPtr)ptr,
                encoded.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to replace UI collection");
        }
        return changed != 0;
    }

    /// <summary>Apply incremental collection changes to <paramref name="collection"/>.</summary>
    public unsafe bool ApplyCollectionDiff(UICollectionId collection, ReadOnlySpan<UICollectionChange> changes)
    {
        byte[] encoded = UIValueCodec.EncodeCollectionChanges(changes);
        byte changed = 0;
        fixed (byte* ptr = encoded)
        {
            StatusCode status = NativeMethods.acacia_ui_collection_apply_diff(
                _canvas,
                collection.Value,
                (IntPtr)ptr,
                encoded.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to apply UI collection diff");
        }
        return changed != 0;
    }

    /// <summary>
    /// Find an element with <paramref name="localId"/> inside the materialized row <paramref name="key"/>
    /// of collection view <paramref name="view"/>.
    /// </summary>
    public unsafe Element? FindCollectionItem(Element view, UICollectionKey key, string localId)
    {
        ArgumentNullException.ThrowIfNull(view);
        byte[] keyBytes = UIValueCodec.EncodeCollectionKey(key);
        byte[] localBytes = UIDomInterop.EncodeUtf8(localId, nameof(localId));
        Entity found = default;
        fixed (byte* keyPtr = keyBytes)
        fixed (byte* localPtr = localBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_collection_find_item(
                _canvas,
                view.Inner,
                (IntPtr)keyPtr,
                keyBytes.Length,
                (IntPtr)localPtr,
                localBytes.Length,
                (IntPtr)(&found)
            );
            UIDomInterop.ThrowIfFailed(status, view.Inner, "Failed to find UI collection item");
        }
        return found.Bits == 0 ? null : new Element(_canvas, found);
    }

    /// <summary>
    /// Scroll and focus the element <paramref name="localId"/> in row <paramref name="key"/>
    /// of collection view <paramref name="view"/>, materializing it if virtualized.
    /// </summary>
    public unsafe Element FocusCollectionItem(Element view, UICollectionKey key, string localId)
    {
        ArgumentNullException.ThrowIfNull(view);
        byte[] keyBytes = UIValueCodec.EncodeCollectionKey(key);
        byte[] localBytes = UIDomInterop.EncodeUtf8(localId, nameof(localId));
        Entity focused = default;
        fixed (byte* keyPtr = keyBytes)
        fixed (byte* localPtr = localBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_collection_focus_item(
                _canvas,
                view.Inner,
                (IntPtr)keyPtr,
                keyBytes.Length,
                (IntPtr)localPtr,
                localBytes.Length,
                (IntPtr)(&focused)
            );
            UIDomInterop.ThrowIfFailed(status, view.Inner, "Failed to focus UI collection item");
        }
        return new Element(_canvas, focused);
    }

    /// <summary>Clear keyboard focus on this document's canvas.</summary>
    public unsafe bool ClearFocus()
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_document_clear_focus(_canvas, (IntPtr)(&changed));
        UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to clear UI focus");
        return changed != 0;
    }

    /// <summary>Move keyboard focus in <paramref name="direction"/> on this document's canvas.</summary>
    public unsafe Element? MoveFocus(UIFocusDirection direction)
    {
        EnumGuards.ThrowIfUndefined(direction, nameof(direction));
        Entity focused = default;
        StatusCode status = NativeMethods.acacia_ui_document_move_focus(_canvas, (uint)direction, (IntPtr)(&focused));
        UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to move UI focus");
        return focused.Bits == 0 ? null : new Element(_canvas, focused);
    }
}
