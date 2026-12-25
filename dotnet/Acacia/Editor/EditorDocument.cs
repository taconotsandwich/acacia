using Acacia.Engine;
using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>
/// DOM document view over one mounted editor UI canvas on the editor session thread.
/// Exposes only the mount lookups and writes the session mount serves.
/// </summary>
public sealed class EditorDocument
{
    private readonly Entity _canvas;

    internal EditorDocument(Entity canvas) => _canvas = canvas;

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
    public unsafe EditorElement? Root
    {
        get
        {
            Entity root = default;
            StatusCode status = NativeMethods.acacia_ui_document_root(_canvas, (IntPtr)(&root));
            UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to read UI document root");
            return root.Bits == 0 ? null : new EditorElement(_canvas, root);
        }
    }

    /// <summary>Wrap a live element entity belonging to this document.</summary>
    public unsafe EditorElement? GetElement(Entity entity)
    {
        if (entity.Bits == 0)
            return null;
        byte valid = 0;
        StatusCode status = NativeMethods.acacia_ui_document_get_element(_canvas, entity, (IntPtr)(&valid));
        UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to resolve UI element");
        return valid == 0 ? null : new EditorElement(_canvas, entity);
    }

    /// <summary>Element matching <paramref name="id"/> (<c>acacia-id</c> or HTML <c>id</c>).</summary>
    public unsafe EditorElement? GetElementById(string id)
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
        return found.Bits == 0 ? null : new EditorElement(_canvas, found);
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

    /// <summary>Clear keyboard focus on this document's canvas.</summary>
    public unsafe bool ClearFocus()
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_document_clear_focus(_canvas, (IntPtr)(&changed));
        UIDomInterop.ThrowIfFailed(status, _canvas, "Failed to clear UI focus");
        return changed != 0;
    }
}
