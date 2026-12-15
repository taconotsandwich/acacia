using System.Text.Json;
using System.Text.Json.Schema;
using System.Text.Json.Serialization;
using Acacia.Shared;

namespace Acacia.Editor.Agentic;

internal sealed partial class AgenticTools
{
    private readonly Dictionary<string, AgenticToolEntry> entries;

    public AgenticTools(IEnumerable<AgenticToolEntry> entries)
    {
        this.entries = new(StringComparer.Ordinal);
        foreach (var entry in entries)
            if (!this.entries.TryAdd(entry.Descriptor.Name, entry))
                throw new InvalidOperationException($"Multiple agentic tools declare '{entry.Descriptor.Name}'");
    }

    public AgenticDescriptor[] List() =>
        entries.Values.Select(entry => entry.Descriptor).OrderBy(entry => entry.Name, StringComparer.Ordinal).ToArray();

    public AgenticDeclaration[] Declarations =>
        List().Select(entry => new AgenticDeclaration(entry.Name, entry.Description, entry.Kind)).ToArray();

    private async Task<object> Invoke(string operation, JsonElement arguments, CancellationToken cancellation)
    {
        try
        {
            if (!entries.TryGetValue(operation, out var entry))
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
