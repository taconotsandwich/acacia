using System.Runtime.InteropServices;
using Acacia.Engine;
using Acacia.Engine.Input;
using Acacia.Engine.UI;

namespace ScriptTestAssembly;

public static class UIPresentationProbe
{
    private static Document? _primary;
    private static Document? _secondary;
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
        if (!condition) throw new InvalidOperationException(operation);
    }

    private static void RequireRefused(UICommandError error, Action call, string operation)
    {
        try { call(); }
        catch (UICommandException refused) when (refused.Error == error) { return; }
        throw new InvalidOperationException($"{operation} was not refused with {error}");
    }

    private static UICollectionKey Key(long value) => new UICollectionKey.Integer(value);

    private static UICollectionRecord Row(long value) => new(Key(value),
        [new UICollectionField(UICollectionFieldId.FromName("label"), new UIValue.Text($"row {value}"))]);

    private static void MountAndWrite(ulong primaryBits, ulong secondaryBits)
    {
        _primary = new UICanvas(new Entity(primaryBits)).Document;
        _secondary = new UICanvas(new Entity(secondaryBits)).Document;
        Require(_primary.DocumentInstance is { } first && _secondary.DocumentInstance is { } second && first != second, "distinct document instances");
        _primaryNote = _primary.GetElementById("note") ?? throw new InvalidOperationException("primary note lookup");
        _title = _secondary.GetElementById("title") ?? throw new InvalidOperationException("title lookup");
        _note = _secondary.GetElementById("note") ?? throw new InvalidOperationException("note lookup");
        Require(
            _note is Node && _note.IsAlive && _note.Dimension == NodeDimension.General,
            "live element is a general Node"
        );
        Require(
            _note.Entity.TryGetNode(out var noteNode) && _note.Equals(noteNode),
            "Entity.TryGetNode round-trips Element"
        );
        var listener = _note.AddEventListener("click", new(Passive: true), static evt => evt.StopPropagation());
        Require(_note.RemoveEventListener(listener), "remove live listener");
        Require(!_note.RemoveEventListener(listener), "removed listener is absent");
        CheckTextField(_secondary.GetElementById("field") ?? throw new InvalidOperationException("field lookup"));
        _view = _secondary.GetElementById("view") ?? throw new InvalidOperationException("collection view lookup");
        _note.TextContent = "managed café 樹";
        Require(_note.TextContent == "managed café 樹", "owned native text result");
        Require(_note.ClassList.Add("narrow"), "authored class width write");
        Require(_secondary.SetBinding(Caption, new UIValue.Text("managed title")), "document binding write");
        Require(_secondary.GetBinding(Caption) == new UIValue.Text("managed title"), "binding readback");
        Require(_primary.GetBinding(Caption) is null or UIValue.None, "binding isolation");
        var records = Enumerable.Range(0, 40).Select(index => Row(index)).ToArray();
        Require(_secondary.ReplaceCollection(Rows, records), "replace keyed collection");
        Require(_secondary.GetCollectionCount(Rows) == 40, "collection count");
        Require(_primary.GetCollectionCount(Rows) == 0, "collection isolation");
        _focused = _secondary.FocusCollectionItem(_view, Key(30), "edit");
        Require(_secondary.FindCollectionItem(_view, Key(30), "edit") == _focused, "focused handle readback");
    }

    private static void CheckTextField(Element field)
    {
        string value = field.Value;
        Require(value == "a\U0001F600\u00E9", "authored field value");
        Require(field.SetTextSelection(3, 1), "select the emoji backwards");
        Require(field.TextSelection == (3, 1), "a selection counts as the string of the value counts");
        Require(field.SetTextSelection(value.Length, value.Length), "caret at the end of the value");
        RequireRefused(
            UICommandError.WrongValueKind, () => field.SetTextSelection(2, 2),
            "caret inside a surrogate pair"
        );
        RequireRefused(UICommandError.WrongValueKind, () => field.SetTextSelection(0, 5), "selection past the value");
        RequireRefused(UICommandError.PropertyNotWritable, () => _note!.SetTextSelection(0, 0), "selection on a label");
        Require(_note!.TextSelection is null, "a label has no selection");
        Require(field.SetTextRanges([new(1, 3, "mark"), new(3, 4, "mark")]), "ranges up to the end of the value");
        RequireRefused(
            UICommandError.WrongValueKind, () => field.SetTextRanges([new(0, 2, "mark")]),
            "range inside a pair"
        );
        Require(!field.Disabled, "an authored field is not disabled");
        field.Disabled = true;
        Require(field.Disabled, "disabled reads back");
    }

    private static void CheckLayoutAndRecycle()
    {
        var ui = _secondary!;
        Require(_primaryNote!.GetBoundingClientRect().Width == 180, "1x authored layout");
        Require(_note!.GetBoundingClientRect().Width == 137, "2x logical typed layout");
        Require(_focused!.GetBoundingClientRect().Height > 0, "keyed focus layout");
        CheckVisibilityAnswers(ui);
        Require(_title!.TextContent == "managed title", "bound title after frame");
        Require(ui.ReplaceCollection(Rows, [Row(100)]), "replace focused collection occupant");
        RequireRefused(
            UICommandError.StaleGeneration, () => _focused.TextContent = "must not apply",
            "stale generation write refusal"
        );
        Require(_title.TextContent == "managed title", "successful read after stale refusal");
        RequireRefused(UICommandError.StaleGeneration, () => _ = _focused.TextContent, "stale generation read refusal");
        Require(!_focused.CheckVisibility(), "a removed element is not visible");
        _replacement = ui.FindCollectionItem(_view!, Key(100), "edit");
        Require(_replacement is not null && _replacement != _focused, "new occupant has a fresh handle");
        _replacement!.TextContent = "after recycling";
    }

    private static void CheckVisibilityAnswers(Document ui)
    {
        var faded = ui.GetElementById("faded") ?? throw new InvalidOperationException("faded lookup");
        var gone = ui.GetElementById("gone") ?? throw new InvalidOperationException("gone lookup");
        Require(_note!.CheckVisibility(), "a shown element is visible");
        Require(_note.CheckVisibility(new(VisibilityProperty: true)), "a shown element is visible when asked");
        Require(faded.CheckVisibility(), "visibility: hidden is visible by default");
        Require(!faded.CheckVisibility(new(VisibilityProperty: true)), "visibility: hidden is not visible when asked");
        Require(!gone.CheckVisibility(), "display: none is not visible");
    }

    private static void CheckRecycledValueAndClearStyle()
    {
        var ui = _secondary!;
        Require(_replacement!.TextContent == "after recycling", "replacement value survived frame");
        Require(ui.GetElementById("missing") is null, "missing authored ID returns null");
        Require(_note!.TextContent == "managed café 樹", "text read after missing lookup");
        RequireRefused(UICommandError.PropertyNotWritable, () => _note.Checked = true, "non-checkbox checked refusal");
        RequireRefused(
            UICommandError.WrongValueKind, () => ui.SetBinding(Caption, new UIValue.Color(new(1, 0, 0, 1))),
            "wrong binding kind refusal"
        );
        Require(_note.ClassList.Remove("narrow"), "clear authored class width");
    }

    private static void CheckRestoredLayout()
    {
        var ui = _secondary!;
        Require(_note!.GetBoundingClientRect().Width == 180, "authored width restored after frame");
        Require(ui.GetCollectionCount(Rows) == 1, "replacement collection count");
        Require(_primaryNote!.TextContent == "authored note", "other document still unchanged");
        _primary = null;
        _secondary = null;
    }
}
