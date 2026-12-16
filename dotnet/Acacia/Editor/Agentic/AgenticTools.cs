using System.Text.Json;

namespace Acacia.Editor.Agentic;

internal sealed partial class AgenticTools
{
    private readonly Dictionary<string, AgenticToolEntry> _entries;

    public AgenticTools(IEnumerable<AgenticToolEntry> entries)
    {
        _entries = new(StringComparer.Ordinal);
        foreach (var entry in entries)
            if (!_entries.TryAdd(entry.Descriptor.Name, entry))
                throw new InvalidOperationException($"Multiple agentic tools declare '{entry.Descriptor.Name}'");
    }

    public AgenticDescriptor[] List() =>
        _entries
            .Values.Select(entry => entry.Descriptor)
            .OrderBy(entry => entry.Name, StringComparer.Ordinal)
            .ToArray();

    public AgenticDeclaration[] Declarations =>
        List().Select(entry => new AgenticDeclaration(entry.Name, entry.Description, entry.Kind)).ToArray();

    private async Task<object> Invoke(string operation, JsonElement arguments, CancellationToken cancellation)
    {
        try
        {
            if (!_entries.TryGetValue(operation, out var entry))
                throw new AgenticToolException("missing_tool", $"No tool named '{operation}' is loaded");
            return new { value = await entry.Invoke(arguments, cancellation) };
        }
        catch (OperationCanceledException) when (cancellation.IsCancellationRequested)
        {
            return new { error = new { code = "cancelled", message = "Invocation cancelled" } };
        }
        catch (AgenticToolException error)
        {
            return new { error = new { code = error.Code, message = error.Message } };
        }
        catch (Exception error)
        {
            return new { error = new { code = "tool_failed", message = error.Message } };
        }
    }
}
