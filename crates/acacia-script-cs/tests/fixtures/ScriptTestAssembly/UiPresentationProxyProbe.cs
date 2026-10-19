using System.Runtime.InteropServices;
using Acacia.Engine;
using Acacia.Engine.UI;

namespace ScriptTestAssembly;

/// <summary>
/// Drives the presentation surface from a thread that holds no world, only a
/// proxy for canvases presented from the thread that does.
/// </summary>
public static class UiPresentationProxyProbe
{
    private static UiPresentation? _presented;
    private static UiElementId _note;
    private static readonly UiBindingId Caption = UiBindingId.From("caption");

    [UnmanagedCallersOnly]
    public static int Step(uint stage, ulong unpresentedBits, ulong presentedBits)
    {
        try
        {
            switch (stage)
            {
                case 0: Write(unpresentedBits, presentedBits); break;
                case 1: ReadForwardedClick(); break;
                default: throw new InvalidOperationException($"Unknown UI proxy probe stage {stage}");
            }
            return 0;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine($"Managed UI proxy stage {stage}: {error}");
            return 1;
        }
    }

    private static void Require(bool condition, string operation)
    {
        if (!condition) throw new InvalidOperationException($"{operation}; last error: {_presented?.LastCommandError}");
    }

    private static void RequireThrows<T>(Action call, string operation) where T : Exception
    {
        try { call(); }
        catch (T) { return; }
        throw new InvalidOperationException($"{operation} did not throw {typeof(T).Name}");
    }

    private static void Write(ulong unpresentedBits, ulong presentedBits)
    {
        var ui = new UICanvas(new EntityRef(new Entity { Bits = presentedBits })).Presentation;
        _presented = ui;
        Require(ui.TryGetDocumentInstance(out _), "document instance from forwarded facts");
        Require(ui.TryFindElement("note", out _note), "element lookup from forwarded facts");
        Require(!ui.TryFindElement("missing", out _), "an unauthored id names nothing");
        Require(ui.ResolveState("proxied").Value != 0, "custom state resolved without the world");
        Require(ui.TrySetText(_note, "proxied note"), "recorded text write");
        Require(ui.TrySetBinding(Caption, new UiValue.Text("proxied title")), "recorded binding write");
        RequireThrows<InvalidOperationException>(() => ui.TryGetText(_note, out _), "a live read without the world");
        var unpresented = new UICanvas(new EntityRef(new Entity { Bits = unpresentedBits })).Presentation;
        RequireThrows<InvalidEntityException>(() => unpresented.TryGetDocumentInstance(out _), "a canvas nobody presented");
    }

    private static void ReadForwardedClick()
    {
        var batch = _presented!.ReadActions(UiActionCursor.Start);
        Require(batch.Error is null, $"forwarded actions read cleanly: {batch.Error}");
        Require(batch.Events.Count(e => e.Kind == UiActionKind.Click && e.Source == _note) == 1, "the forwarded click on the note");
        Require(batch.NextCursor.Value == batch.Events[^1].Sequence + 1, "the cursor resumes after the last forwarded action");
    }
}
