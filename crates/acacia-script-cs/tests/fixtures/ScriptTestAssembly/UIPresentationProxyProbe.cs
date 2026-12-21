using System.Runtime.InteropServices;
using Acacia.Engine;
using Acacia.Engine.UI;

namespace ScriptTestAssembly;

/// <summary>
/// Drives the DOM document surface from a thread that holds no world, only a
/// fallback proxy for canvases presented from the thread that does.
/// </summary>
public static class UIPresentationProxyProbe
{
    private static Document? _presented;
    private static Element? _note;
    private static readonly UIBindingId Caption = UIBindingId.FromName("caption");

    [UnmanagedCallersOnly]
    public static int Step(uint stage, ulong unpresentedBits, ulong presentedBits)
    {
        try
        {
            switch (stage)
            {
                case 0: Write(unpresentedBits, presentedBits); break;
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
        if (!condition) throw new InvalidOperationException(operation);
    }

    private static void RequireThrows<T>(Action call, string operation) where T : Exception
    {
        try { call(); }
        catch (T) { return; }
        throw new InvalidOperationException($"{operation} did not throw {typeof(T).Name}");
    }

    private static void Write(ulong unpresentedBits, ulong presentedBits)
    {
        var ui = new UICanvas(new Entity(presentedBits)).Document;
        _presented = ui;
        Require(ui.IsMounted && ui.DocumentInstance is not null, "document instance from forwarded facts");
        _note = ui.GetElementById("note");
        Require(_note is not null, "element lookup from forwarded facts");
        Require(ui.GetElementById("missing") is null, "an unauthored id names nothing");
        Require(ui.ResolveState("proxied") is { Value: > 0 }, "custom state resolved without the world");
        _note!.TextContent = "proxied note";
        Require(ui.SetBinding(Caption, new UIValue.Text("proxied title")), "recorded binding write");
        RequireThrows<InvalidOperationException>(() => _ = _note.TextContent, "a live read without the world");
        var unpresented = new UICanvas(new Entity(unpresentedBits)).Document;
        Require(!unpresented.IsMounted && unpresented.DocumentInstance is null, "a canvas nobody presented");
    }
}
