using System.Numerics;
using System.Text.Json;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.Engine.Mathematics;
using Acacia.Engine.UI;

namespace Acacia.Editor.Authoring;

/// <summary>
/// The tools of one load of the editor code, and which one is active. The
/// native editor decides which tool is active and tells this host; the host
/// runs the tools' callbacks.
/// </summary>
internal sealed class EditorToolHost
{
    private readonly Dictionary<string, EditorTool> _tools = new(StringComparer.Ordinal);
    private EditorTool? _active;

    /// <summary>Create the declared tools and run their OnEnable. A tool that fails is reported and left out.</summary>
    public void Enable(IEnumerable<EditorToolEntry> entries)
    {
        foreach (var entry in entries)
        {
            try
            {
                var tool = entry.Create();
                tool.Enable();
                _tools[entry.Descriptor.Id] = tool;
            }
            catch (Exception error)
            {
                EditorReports.Error($"Acacia editor tool '{entry.Descriptor.Id}' failed to enable: {error}");
            }
        }
    }

    /// <summary>Deactivate the active tool, then run every tool's OnDisable.</summary>
    public void Disable()
    {
        try
        {
            Deactivate();
        }
        catch (Exception error)
        {
            EditorReports.Error($"Acacia editor tool failed while it was deactivated: {error}");
        }

        foreach (var (id, tool) in _tools)
        {
            try
            {
                tool.Disable();
            }
            catch (Exception error)
            {
                EditorReports.Error($"Acacia editor tool '{id}' failed to disable: {error}");
            }
        }

        _tools.Clear();
    }

    /// <summary>
    /// Make <paramref name="id"/> the active tool, or none for an empty id,
    /// after deactivating the tool that was active. False when the tool says
    /// it is not available, which leaves none active.
    /// </summary>
    public bool Activate(string id)
    {
        Deactivate();
        if (id.Length == 0)
        {
            return true;
        }

        if (!_tools.TryGetValue(id, out var tool))
        {
            throw new InvalidOperationException($"Editor tool '{id}' is not enabled.");
        }

        if (!tool.CallIsAvailable())
        {
            return false;
        }

        _active = tool;
        try
        {
            tool.Activated();
        }
        catch
        {
            _active = null;
            throw;
        }

        return true;
    }

    public bool IsAvailable(string id) => _tools.TryGetValue(id, out var tool) && tool.CallIsAvailable();

    public ToolResponse Pointer(in ToolPointerEvent e) => _active?.Pointer(e) ?? ToolResponse.Ignored;

    /// <summary>Deliver a declarative handle event serialized by the native editor to the active tool.</summary>
    public void Handle(byte[] eventJson)
    {
        if (_active is null)
        {
            return;
        }

        var e = DecodeHandleEvent(eventJson);
        _active.Handle(e);
    }

    internal static ToolHandleEvent DecodeHandleEvent(byte[] eventJson)
    {
        using var document = JsonDocument.Parse(eventJson);
        var root = document.RootElement;
        var id = root.GetProperty("id").GetUInt64();
        var phase = ParsePhase(root.GetProperty("phase").GetString());
        var value = ParseValue(root.GetProperty("value"));
        var modifiers = root.TryGetProperty("modifiers", out var mods) ? ParseModifiers(mods) : UIActionModifiers.None;
        return new ToolHandleEvent(id, phase, value, modifiers);
    }

    private static ToolHandlePhase ParsePhase(string? phase) =>
        phase switch
        {
            "started" => ToolHandlePhase.Started,
            "changed" => ToolHandlePhase.Changed,
            "ended" => ToolHandlePhase.Ended,
            "clicked" => ToolHandlePhase.Clicked,
            "cancelled" => ToolHandlePhase.Cancelled,
            _ => throw new ArgumentException($"Unknown tool handle phase '{phase}'."),
        };

    private static ToolHandleValue ParseValue(JsonElement element)
    {
        var kind = element.GetProperty("kind").GetString();
        return kind switch
        {
            "position2D" => new ToolHandleValue.Position2D(ReadVector2(element.GetProperty("value"))),
            "position3D" => new ToolHandleValue.Position3D(ReadVector3(element.GetProperty("value"))),
            "rotation" => new ToolHandleValue.Rotation(ReadQuaternion(element.GetProperty("value"))),
            "scale" => new ToolHandleValue.Scale(ReadVector3(element.GetProperty("value"))),
            "scalar" => new ToolHandleValue.Scalar(element.GetProperty("value").GetSingle()),
            "bounds2D" => new ToolHandleValue.Bounds2D(
                Rect.FromMinMax(ReadVector2(element.GetProperty("min")), ReadVector2(element.GetProperty("max")))
            ),
            "bounds3D" => new ToolHandleValue.Bounds3D(
                new Aabb3D(ReadVector3(element.GetProperty("min")), ReadVector3(element.GetProperty("max")))
            ),
            "button" => new ToolHandleValue.Button(),
            _ => throw new ArgumentException($"Unknown tool handle value kind '{kind}'."),
        };
    }

    private static UIActionModifiers ParseModifiers(JsonElement element)
    {
        var modifiers = UIActionModifiers.None;
        if (element.TryGetProperty("shift", out var shift) && shift.GetBoolean())
        {
            modifiers |= UIActionModifiers.Shift;
        }

        if (element.TryGetProperty("control", out var control) && control.GetBoolean())
        {
            modifiers |= UIActionModifiers.Control;
        }

        if (element.TryGetProperty("alt", out var alt) && alt.GetBoolean())
        {
            modifiers |= UIActionModifiers.Alt;
        }

        if (element.TryGetProperty("meta", out var meta) && meta.GetBoolean())
        {
            modifiers |= UIActionModifiers.Meta;
        }

        return modifiers;
    }

    private static Vector2 ReadVector2(JsonElement array) => new(array[0].GetSingle(), array[1].GetSingle());

    private static Vector3 ReadVector3(JsonElement array) =>
        new(array[0].GetSingle(), array[1].GetSingle(), array[2].GetSingle());

    private static Quaternion ReadQuaternion(JsonElement array) =>
        new(array[0].GetSingle(), array[1].GetSingle(), array[2].GetSingle(), array[3].GetSingle());

    /// <summary>
    /// Offer the key named <paramref name="name"/>, an <see cref="Acacia.Engine.Input.Key"/> name, to the active tool.
    /// </summary>
    public ToolResponse Key(string name, bool pressed, UIActionModifiers modifiers)
    {
        if (_active is null || !DataValueReader.TryParseEnum(name, out Key key))
        {
            return ToolResponse.Ignored;
        }

        return _active.Key(new ToolKeyEvent(key, pressed, modifiers));
    }

    /// <summary>
    /// The active tool's shapes for the view, as the JSON array the native editor reads; none without an active tool.
    /// </summary>
    public byte[] Draw(Matrix4x4 viewProjection, Vector2 viewSize)
    {
        var context = new ToolDrawContext(viewProjection, viewSize);
        _active?.Draw(context);
        return context.ToBytes();
    }

    private void Deactivate()
    {
        var previous = _active;
        _active = null;
        previous?.WillBeDeactivated();
    }
}
