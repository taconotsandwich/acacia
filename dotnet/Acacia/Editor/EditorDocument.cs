using Acacia.Engine;
using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>
/// DOM document view over one mounted editor UI canvas on the editor session thread.
/// Exposes only the mount lookups and writes the session mount serves.
/// </summary>
public sealed class EditorDocument
{
    private readonly Document _inner;
    private readonly UIDocumentInstanceId _documentInstance;

    internal EditorDocument(Entity canvas, UIDocumentInstanceId documentInstance = default)
    {
        _inner = new Document(canvas);
        _documentInstance = documentInstance;
    }

    /// <summary>Canvas entity this document addresses.</summary>
    public Entity Canvas => _inner.Canvas;

    /// <summary>Whether this document's mount is still live.</summary>
    public bool IsMounted => _inner.IsMounted;

    /// <summary>Identity of the mounted document instance this handle belongs to.</summary>
    public UIDocumentInstanceId DocumentInstance => _documentInstance;

    /// <summary>Root element of the mounted document, when mounted.</summary>
    public EditorElement? Root => _inner.Root is { } root ? new EditorElement(this, root) : null;

    /// <summary>Wrap a live element entity belonging to this document.</summary>
    public EditorElement? GetElement(Entity entity) =>
        _inner.GetElement(entity) is { } element ? new EditorElement(this, element) : null;

    /// <summary>Element matching <paramref name="id"/> (<c>acacia-id</c> or HTML <c>id</c>).</summary>
    public EditorElement? GetElementById(string id) =>
        _inner.GetElementById(id) is { } element ? new EditorElement(this, element) : null;

    /// <summary>Intern a CSS custom state name for <c>:state(...)</c> matching.</summary>
    public UIStateId? ResolveState(string name) => _inner.ResolveState(name);

    /// <summary>Write <paramref name="value"/> into binding slot <paramref name="binding"/>.</summary>
    public void SetBinding(UIBindingId binding, UIValue value) => _ = _inner.SetBinding(binding, value);

    /// <summary>Apply a transactional batch of binding writes.</summary>
    public void ApplyBindings(ReadOnlySpan<UIBindingWrite> updates) => _ = _inner.ApplyBindings(updates);

    /// <summary>Replace all records in <paramref name="collection"/>.</summary>
    public void ReplaceCollection(UICollectionId collection, ReadOnlySpan<UICollectionRecord> records) =>
        _ = _inner.ReplaceCollection(collection, records);

    /// <summary>Apply incremental collection changes to <paramref name="collection"/>.</summary>
    public void ApplyCollectionDiff(UICollectionId collection, ReadOnlySpan<UICollectionChange> changes) =>
        _ = _inner.ApplyCollectionDiff(collection, changes);

    /// <summary>Clear keyboard focus on this document's canvas.</summary>
    public void ClearFocus() => _ = _inner.ClearFocus();
}
