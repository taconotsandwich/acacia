using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Serialization;

namespace Acacia.Editor.Authoring;

/// <summary>
/// The tools of one load of the editor code, and which one is active. The
/// native editor decides which tool is active and tells this host; the host
/// runs the tools' callbacks.
/// </summary>
internal sealed class EditorToolHost
{
    private readonly Dictionary<string, EditorTool> tools = new(StringComparer.Ordinal);
    private EditorTool? active;

    /// <summary>Create the declared tools and run their OnEnable. A tool that fails is reported and left out.</summary>
    public void Enable(IEnumerable<EditorToolEntry> entries)
    {
        foreach (var entry in entries)
        {
            try
            {
                var tool = entry.Create();
                tool.Enable();
                tools[entry.Descriptor.Id] = tool;
            }
            catch (Exception error)
            {
                Console.Error.WriteLine($"Acacia editor tool '{entry.Descriptor.Id}' failed to enable: {error}");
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
            Console.Error.WriteLine($"Acacia editor tool failed while it was deactivated: {error}");
        }

        foreach (var (id, tool) in tools)
        {
            try
            {
                tool.Disable();
            }
            catch (Exception error)
            {
                Console.Error.WriteLine($"Acacia editor tool '{id}' failed to disable: {error}");
            }
        }

        tools.Clear();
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

        if (!tools.TryGetValue(id, out var tool))
        {
            throw new InvalidOperationException($"Editor tool '{id}' is not enabled.");
        }

        if (!tool.IsAvailable())
        {
            return false;
        }

        active = tool;
        try
        {
            tool.Activated();
        }
        catch
        {
            active = null;
            throw;
        }

        return true;
    }

    public bool IsAvailable(string id) => tools.TryGetValue(id, out var tool) && tool.IsAvailable();

    public ToolResponse Pointer(in ToolPointerEvent e) => active?.Pointer(e) ?? ToolResponse.Ignored;

    /// <summary>Offer the key named <paramref name="name"/>, an <see cref="Acacia.Engine.Key"/> name, to the active tool.</summary>
    public ToolResponse Key(string name, bool pressed, ToolModifiers modifiers)
    {
        if (active is null || !DataValueReader.TryParseEnum(name, out Key key))
        {
            return ToolResponse.Ignored;
        }

        return active.Key(new ToolKeyEvent(key, pressed, modifiers));
    }

    /// <summary>The active tool's shapes for the view, as the JSON array the native editor reads; none without an active tool.</summary>
    public byte[] Draw(Matrix4x4 viewProjection, Vector2 viewSize)
    {
        var context = new ToolDrawContext(viewProjection, viewSize);
        active?.Draw(context);
        return context.ToBytes();
    }

    private void Deactivate()
    {
        var previous = active;
        active = null;
        previous?.WillBeDeactivated();
    }
}

/// <summary>A declared tool and how to create it.</summary>
internal sealed record EditorToolEntry(EditorToolDescriptor Descriptor, Func<EditorTool> Create);
