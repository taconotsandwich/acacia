using System.Runtime.InteropServices;
using Acacia.Engine;
using Acacia.Engine.Input;
using Acacia.Engine.UI;

namespace ScriptTestAssembly;

public static class UIPresentationProbe
{
    private static UIPresentation? _primary;
    private static UIPresentation? _secondary;
    private static Element? _primaryNote;
    private static Element? _title;
    private static Element? _note;
    private static Element? _view;
    private static Element? _focused;
    private static Element? _replacement;
    private static readonly UIBindingId Caption = UIBindingId.FromName("caption");
    private static readonly UICollectionId Rows = UICollectionId.FromName("rows");

    [UnmanagedCallersOnly]
    public static int Step(uint stage, ulong primaryBits, ulong secondaryBits)
    {
        try
        {
            switch (stage)
            {
                case 0: MountAndWrite(primaryBits, secondaryBits); break;
                case 1: CheckLayoutAndRecycle(); break;
                case 2: CheckRecycledValueAndClearStyle(); break;
                case 3: CheckRestoredLayout(); break;
                default: throw new InvalidOperationException($"Unknown UI probe stage {stage}");
            }
            return 0;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine($"Managed UI presentation stage {stage}: {error}");
            return 1;
        }
    }

    private static void Require(bool condition, string operation)
    {
        if (!condition) throw new InvalidOperationException($"{operation}; last error: {_secondary?.LastCommandError}");
    }

    private static UICollectionKey Key(long value) => new(UICollectionKeyKind.Integer, value, string.Empty);

    private static UICollectionRecord Row(long value) => new(Key(value),
        [new UICollectionField(UICollectionFieldId.FromName("label"), new UIValue.Text($"row {value}"))]);

    private static void MountAndWrite(ulong primaryBits, ulong secondaryBits)
    {
        _primary = new UICanvas(new Entity(primaryBits)).Presentation;
        _secondary = new UICanvas(new Entity(secondaryBits)).Presentation;
        Require(_primary.TryGetDocumentInstance(out var first), "primary mount");
        Require(_secondary.TryGetDocumentInstance(out var second) && first != second, "distinct document instances");
        Require(_primary.TryFindElement("note", out _primaryNote), "primary note lookup");
        Require(_secondary.TryFindElement("title", out _title), "title lookup");
        Require(_secondary.TryFindElement("note", out _note), "note lookup");
        Require(
            _note is Node && _note.IsAlive && _note.Dimension == NodeDimension.General,
            "live element is a general Node"
        );
        Require(
            _note!.Entity.TryGetNode(out var noteNode) && _note.Equals(noteNode),
            "Entity.TryGetNode round-trips Element"
        );
        var listener = _secondary.AddEventListener(
            _note!, "click", new(Passive: true), static evt => evt.StopPropagation())
            ?? throw new InvalidOperationException($"register live listener: {_secondary.LastCommandError}");
        Require(_secondary.RemoveEventListener(_note!, listener), "remove live listener");
        Require(!_secondary.RemoveEventListener(_note!, listener), "removed listener is absent");
        Require(_secondary.TryFindElement("view", out _view), "collection view lookup");
        Require(_secondary.TrySetText(_note!, "managed café 樹"), "UTF-8 text write");
        Require(_secondary.TryGetText(_note!, out var text) && text == "managed café 樹", "owned native text result");
        Require(_secondary.TrySetClass(_note!, "narrow", true), "authored class width write");
        Require(_secondary.TrySetBinding(Caption, new UIValue.Text("managed title")), "document binding write");
        Require(_secondary.TryGetBinding(Caption, out var bound) && bound == new UIValue.Text("managed title"), "binding readback");
        Require(_primary.TryGetBinding(Caption, out var untouched) && untouched is UIValue.None, "binding isolation");
        var records = Enumerable.Range(0, 40).Select(index => Row(index)).ToArray();
        Require(_secondary.ReplaceCollection(Rows, records), "replace keyed collection");
        Require(_secondary.TryGetCollectionCount(Rows, out var count) && count == 40, "collection count");
        Require(_primary.TryGetCollectionCount(Rows, out var empty) && empty == 0, "collection isolation");
        Require(_secondary.TryFocusCollectionItem(_view!, Key(30), "edit", out _focused), "command 41 materializes keyed focus");
        Require(_secondary.TryFindCollectionItem(_view!, Key(30), "edit", out var found) && found == _focused, "focused handle readback");
    }

    private static void CheckLayoutAndRecycle()
    {
        var primary = _primary!;
        var ui = _secondary!;
        Require(primary.TryGetRect(_primaryNote!, out var first) && first.Size.X == 180 && first.Window != 27, "1x authored layout");
        Require(ui.TryGetRect(_note!, out var second) && second.Size.X == 137 && second.Window == 27, "2x logical typed layout");
        Require(ui.TryGetRect(_focused!, out var focused) && focused.Size.Y > 0 && focused.Window == 27, "keyed focus layout");
        Require(ui.TryGetText(_title!, out var title) && title == "managed title", "bound title after frame");
        Require(ui.ReplaceCollection(Rows, [Row(100)]), "replace focused collection occupant");
        Require(!ui.TrySetText(_focused!, "must not apply") && ui.LastCommandError == UICommandError.StaleGeneration, "stale generation write refusal");
        Require(ui.TryGetText(_title!, out title) && title == "managed title" && ui.LastCommandError is null, "successful command clears last error");
        Require(!ui.TryGetText(_focused!, out _) && ui.LastCommandError == UICommandError.StaleGeneration, "stale generation read refusal");
        Require(ui.TryFindCollectionItem(_view!, Key(100), "edit", out _replacement) && _replacement != _focused && ui.LastCommandError is null, "new occupant has a fresh handle");
        Require(ui.TrySetText(_replacement!, "after recycling"), "write replacement occupant");
    }

    private static void CheckRecycledValueAndClearStyle()
    {
        var ui = _secondary!;
        Require(ui.TryGetText(_replacement!, out var text) && text == "after recycling", "replacement value survived frame");
        Require(!ui.TryFindElement("missing", out _) && ui.LastCommandError == UICommandError.UnknownElement, "missing authored ID refusal");
        Require(ui.TryGetText(_note!, out text) && text == "managed café 樹" && ui.LastCommandError is null, "clear lookup error on text read");
        Require(
            !ui.TrySetChecked(_note!, true)
                && ui.LastCommandError == UICommandError.PropertyNotWritable,
            "non-checkbox checked refusal");
        Require(
            !ui.TrySetBinding(Caption, new UIValue.Color(new(1, 0, 0, 1)))
                && ui.LastCommandError == UICommandError.WrongValueKind,
            "wrong binding kind refusal");
        Require(ui.TrySetClass(_note!, "narrow", false) && ui.LastCommandError is null, "clear authored class width");
    }

    private static void CheckRestoredLayout()
    {
        var ui = _secondary!;
        Require(ui.TryGetRect(_note!, out var rect) && rect.Size.X == 180, "authored width restored after frame");
        Require(ui.TryGetCollectionCount(Rows, out var count) && count == 1, "replacement collection count");
        Require(_primary!.TryGetText(_primaryNote!, out var text) && text == "authored note", "other document still unchanged");
        _primary = null;
        _secondary = null;
    }
}
