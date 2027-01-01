using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using Acacia.Editor.Authoring;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.UI;

namespace Acacia.Editor;

// The native editor's calls into the tools of the running startup session.
// Each returns -2 after recording the error ReadStartupError reads.
internal static partial class EditorPluginBootstrap
{
    [ThreadStatic]
    private static byte[]? _toolDrawing;

    /// <summary>
    /// Activate the tool <paramref name="idPtr"/> names, or none for an empty id: 1 when active, 0 when not available.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ActivateStartupTool))]
    public static unsafe int ActivateStartupTool(byte* idPtr, int idLen) =>
        InvokeStartupTool(idPtr, idLen, (tools, id) => tools.Activate(id) ? 1 : 0);

    [UnmanagedCallersOnly(EntryPoint = nameof(IsStartupToolAvailable))]
    public static unsafe int IsStartupToolAvailable(byte* idPtr, int idLen) =>
        InvokeStartupTool(idPtr, idLen, (tools, id) => tools.IsAvailable(id) ? 1 : 0);

    /// <summary>
    /// Offer a pointer event to the active tool. <paramref name="values"/> holds
    /// the panel position, ray origin and direction, column-major view projection,
    /// and logical view size. Returns the
    /// <see cref="ToolResponse"/>.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(PointerStartupTool))]
    public static unsafe int PointerStartupTool(int phase, int button, int modifiers, float* values)
    {
        if (
            values is null
            || !EnumGuards.IsDefined((ToolPointerPhase)phase)
            || !EnumGuards.IsDefined((ToolPointerButton)button)
        )
        {
            return ToolFailed(new ArgumentException("Managed editor tool pointer received an invalid event."));
        }

        Ray ray;
        try
        {
            ray = new Ray(new Vector3(values[2], values[3], values[4]), new Vector3(values[5], values[6], values[7]));
        }
        catch (ArgumentOutOfRangeException error)
        {
            return ToolFailed(error);
        }

        var e = new ToolPointerEvent(
            (ToolPointerPhase)phase,
            (ToolPointerButton)button,
            Modifiers(modifiers),
            new Vector2(values[0], values[1]),
            ray,
            new Matrix4x4(
                values[8],
                values[9],
                values[10],
                values[11],
                values[12],
                values[13],
                values[14],
                values[15],
                values[16],
                values[17],
                values[18],
                values[19],
                values[20],
                values[21],
                values[22],
                values[23]
            ),
            new Vector2(values[24], values[25])
        );
        return InvokeStartupTool(null, 0, (tools, _) => (int)tools.Pointer(e));
    }

    /// <summary>
    /// Deliver a declarative handle event serialized as UTF-8 JSON to the active tool. Returns 0 on success.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(HandleStartupTool))]
    public static unsafe int HandleStartupTool(byte* request, int length)
    {
        if (request is null || length <= 0)
        {
            return ToolFailed(new ArgumentException("Managed editor tool handle received an invalid event."));
        }

        var eventJson = new ReadOnlySpan<byte>(request, length).ToArray();
        return InvokeStartupTool(null, 0, (tools, _) =>
        {
            tools.Handle(eventJson);
            return 0;
        });
    }

    /// <summary>
    /// Offer the key <paramref name="namePtr"/> names to the active tool. Returns the <see cref="ToolResponse"/>.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(KeyStartupTool))]
    public static unsafe int KeyStartupTool(byte* namePtr, int nameLen, int pressed, int modifiers) =>
        InvokeStartupTool(namePtr, nameLen, (tools, name) => (int)tools.Key(name, pressed != 0, Modifiers(modifiers)));

    /// <summary>
    /// Run the active tool's OnDraw for the view <paramref name="request"/>
    /// holds (<c>{viewProjection, size}</c> JSON), returning the length of the
    /// JSON shapes it drew; a second call with no request and a buffer that
    /// large copies them.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(DrawStartupTool))]
    public static unsafe int DrawStartupTool(byte* request, int length, byte* output, int capacity)
    {
        if (request is not null)
        {
            _toolDrawing = null;
            if (length < 0)
            {
                return ToolFailed(new ArgumentException("Managed editor tool drawing received an invalid view."));
            }

            var view = new ReadOnlySpan<byte>(request, length).ToArray();
            return InvokeStartupTool(null, 0, (tools, _) =>
            {
                var (viewProjection, size) = ToolDrawContext.ReadView(view);
                _toolDrawing = tools.Draw(viewProjection, size);
                return _toolDrawing.Length;
            });
        }

        var drawing = _toolDrawing;
        _toolDrawing = null;
        if (output is null || drawing is null || capacity < drawing.Length)
        {
            return ToolFailed(new ArgumentException("Managed editor tool drawing was read without being drawn."));
        }

        drawing.CopyTo(new Span<byte>(output, capacity));
        return drawing.Length;
    }

    private static UIActionModifiers Modifiers(int bits) =>
        (UIActionModifiers)bits
        & (UIActionModifiers.Shift | UIActionModifiers.Control | UIActionModifiers.Alt | UIActionModifiers.Meta);

    private static unsafe int InvokeStartupTool(byte* textPtr, int textLen, Func<EditorToolHost, string, int> callback)
    {
        try
        {
            _startupError = null;
            var text = textPtr is null && textLen == 0 ? string.Empty : DecodeString(textPtr, textLen);
            lock (StartupGate)
            {
                var session = _startupSession
                    ?? throw new InvalidOperationException("No managed editor startup session is loaded.");
                var result = 0;
                session.Invoke(() => result = callback(session.Tools, text));
                return result;
            }
        }
        catch (Exception error)
        {
            return ToolFailed(error);
        }
    }

    private static int ToolFailed(Exception error)
    {
        _startupError = Encoding.UTF8.GetBytes(error.ToString());
        Console.Error.WriteLine("Acacia editor tool callback failed: " + error);
        return -2;
    }
}
