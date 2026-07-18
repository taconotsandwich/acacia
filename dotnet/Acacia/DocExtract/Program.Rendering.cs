using System.Reflection;
using System.Globalization;
using System.ComponentModel;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Xml.Linq;

internal sealed partial class DocumentationExtractor
{
string SlugifyNamespace(string ns) =>
    ns.ToLowerInvariant().Replace(".", "-", StringComparison.Ordinal);

string SlugifyTypeName(string name) =>
    name.Replace("<", "_", StringComparison.Ordinal).Replace(">", "_", StringComparison.Ordinal);

string TypeSlug(TypeInfo type, Dictionary<string, List<TypeInfo>> typesByName)
{
    var sameNameTypes = typesByName.GetValueOrDefault(type.Name) ?? [];
    if (sameNameTypes.Count <= 1)
        return SlugifyTypeName(type.Name);

    var relativeName = StripEnginePrefix(type.FullName)
        .Replace("+", "_", StringComparison.Ordinal)
        .Replace(".", "_", StringComparison.Ordinal);
    return SlugifyTypeName(relativeName);
}

string TypeDisplayName(TypeInfo type, Dictionary<string, List<TypeInfo>> typesByName)
{
    var sameNameTypes = typesByName.GetValueOrDefault(type.Name) ?? [];
    if (sameNameTypes.Count <= 1)
        return type.Name;

    return StripEnginePrefix(type.FullName).Replace("+", ".", StringComparison.Ordinal);
}

string StripEnginePrefix(string name)
{
    const string prefix = "Acacia.Engine.";
    return name.StartsWith(prefix, StringComparison.Ordinal) ? name[prefix.Length..] : name;
}

string EscapeHtml(string text) =>
    text.Replace("&", "&amp;", StringComparison.Ordinal)
        .Replace("<", "&lt;", StringComparison.Ordinal)
        .Replace(">", "&gt;", StringComparison.Ordinal);

string LinkifyType(string typeStr, Dictionary<string, string> typeLinks)
{
    foreach (var modifier in new[] { "out ", "ref ", "in " })
    {
        if (typeStr.StartsWith(modifier, StringComparison.Ordinal))
            return $"{modifier}{LinkifyType(typeStr[modifier.Length..], typeLinks)}";
    }

    var genericStart = typeStr.LastIndexOf('<');
    if (genericStart > 0 && typeStr.EndsWith('>'))
    {
        var outer = typeStr[..genericStart];
        var inner = typeStr[(genericStart + 1)..^1];
        var linkedInner = string.Join(", ", inner.Split(", ").Select(t => LinkifyType(t, typeLinks)));
        return $"{LinkifyType(outer, typeLinks)}&lt;{linkedInner}&gt;";
    }

    if (typeStr.EndsWith("[]", StringComparison.Ordinal))
        return $"{LinkifyType(typeStr[..^2], typeLinks)}[]";

    if (typeStr.EndsWith("?", StringComparison.Ordinal))
        return $"{LinkifyType(typeStr[..^1], typeLinks)}?";

    var simpleName = typeStr.Contains('.', StringComparison.Ordinal)
        ? typeStr[(typeStr.LastIndexOf('.') + 1)..]
        : typeStr;
    var linkPath = typeLinks.GetValueOrDefault(typeStr) ?? typeLinks.GetValueOrDefault(simpleName);
    return linkPath is not null ? $"[{simpleName}]({linkPath})" : typeStr;
}

string AccessBadge(PropertyInfo2 prop)
{
    if (prop.HasGet && prop.HasSet) return "get; set;";
    if (prop.HasGet) return "get;";
    if (prop.HasSet) return "set;";
    return "";
}

string FormatSignature(MethodInfo2 method)
{
    var staticMod = method.IsStatic ? "static " : "";
    var parameters = string.Join(", ", method.Parameters.Select(p =>
    {
        var value = $"{p.Type} {p.Name}";
        if (p.IsOptional && p.DefaultValue is not null)
            value += $" = {p.DefaultValue}";
        return value;
    }));
    return $"{staticMod}{method.ReturnType} {method.Name}({parameters})";
}

string GenerateTypePage(
    TypeInfo type,
    Dictionary<string, List<TypeInfo>> typesByName,
    Dictionary<string, string> typeLinks)
{
    var lines = new List<string>();
    var displayName = TypeDisplayName(type, typesByName);

    lines.Add("---");
    lines.Add($"title: {JsonSerializer.Serialize(displayName)}");
    lines.Add("---");
    lines.Add("");

    var badges = new[] { type.Kind }
        .Concat(type.Modifiers)
        .Select(b => $"<Badge type=\"info\" text=\"{b}\" />");
    lines.Add($"# {EscapeHtml(displayName)} {string.Join(" ", badges)}");
    lines.Add("");

    if (!string.IsNullOrEmpty(type.Summary))
    {
        lines.Add(type.Summary);
        lines.Add("");
    }

    if (type.BaseType is not null)
    {
        lines.Add($"**Inherits from:** {LinkifyType(type.BaseType, typeLinks)}");
        lines.Add("");
    }

    if (type.Interfaces.Count > 0)
    {
        var linked = string.Join(", ", type.Interfaces.Select(i => LinkifyType(i, typeLinks)));
        lines.Add($"**Implements:** {linked}");
        lines.Add("");
    }

    if (!string.IsNullOrEmpty(type.Remarks))
    {
        lines.Add("## Description");
        lines.Add("");
        lines.Add(type.Remarks);
        lines.Add("");
    }

    if (type.EnumValues.Count > 0)
    {
        lines.Add("## Values");
        lines.Add("");
        lines.Add("| Name | Value | Description |");
        lines.Add("|------|-------|-------------|");
        foreach (var value in type.EnumValues)
            lines.Add($"| `{value.Name}` | {value.Value} | {value.Summary} |");
        lines.Add("");
    }

    AddFields(lines, "## Static Fields", type.Fields.Where(f => f.IsStatic), typeLinks);
    AddFields(lines, "## Fields", type.Fields.Where(f => !f.IsStatic), typeLinks);
    AddProperties(lines, "## Static Properties", type.Properties.Where(p => p.IsStatic), typeLinks);
    AddProperties(lines, "## Properties", type.Properties.Where(p => !p.IsStatic), typeLinks);

    var staticMethods = type.Methods.Where(m => m.IsStatic).ToList();
    if (staticMethods.Count > 0)
    {
        lines.Add("## Static Methods");
        lines.Add("");
        foreach (var method in staticMethods)
            RenderMethod(lines, method, typeLinks);
    }

    var instanceMethods = type.Methods.Where(m => !m.IsStatic).ToList();
    if (instanceMethods.Count > 0)
    {
        lines.Add("## Methods");
        lines.Add("");
        foreach (var method in instanceMethods)
            RenderMethod(lines, method, typeLinks);
    }

    if (type.Events.Count > 0)
    {
        lines.Add("## Events");
        lines.Add("");
        lines.Add("| Name | Type | Description |");
        lines.Add("|------|------|-------------|");
        foreach (var evt in type.Events)
            lines.Add($"| `{evt.Name}` | {LinkifyType(evt.Type, typeLinks)} | {evt.Summary} |");
        lines.Add("");
    }

    return string.Join("\n", lines);
}

void AddFields(
    List<string> lines,
    string heading,
    IEnumerable<FieldInfo2> fields,
    Dictionary<string, string> typeLinks)
{
    var fieldList = fields.ToList();
    if (fieldList.Count == 0)
        return;

    lines.Add(heading);
    lines.Add("");
    lines.Add("| Name | Type | Description |");
    lines.Add("|------|------|-------------|");
    foreach (var field in fieldList)
    {
        var readOnly = field.IsReadOnly ? " `readonly`" : "";
        lines.Add($"| `{field.Name}` | {LinkifyType(field.Type, typeLinks)}{readOnly} | {field.Summary} |");
    }
    lines.Add("");
}

void AddProperties(
    List<string> lines,
    string heading,
    IEnumerable<PropertyInfo2> properties,
    Dictionary<string, string> typeLinks)
{
    var propList = properties.ToList();
    if (propList.Count == 0)
        return;

    lines.Add(heading);
    lines.Add("");
    lines.Add("| Name | Type | Access | Description |");
    lines.Add("|------|------|--------|-------------|");
    foreach (var prop in propList)
        lines.Add($"| `{prop.Name}` | {LinkifyType(prop.Type, typeLinks)} | {AccessBadge(prop)} | {prop.Summary} |");
    lines.Add("");
}

void RenderMethod(List<string> lines, MethodInfo2 method, Dictionary<string, string> typeLinks)
{
    lines.Add($"### {EscapeHtml(method.Name)}");
    lines.Add("");
    lines.Add("```csharp");
    lines.Add(FormatSignature(method));
    lines.Add("```");
    lines.Add("");

    if (!string.IsNullOrEmpty(method.Summary))
    {
        lines.Add(method.Summary);
        lines.Add("");
    }

    if (method.Parameters.Count > 0 && method.Parameters.Any(p => !string.IsNullOrEmpty(p.Doc)))
    {
        lines.Add("**Parameters:**");
        lines.Add("");
        lines.Add("| Name | Type | Description |");
        lines.Add("|------|------|-------------|");
        foreach (var param in method.Parameters)
        {
            var defaultValue = param.IsOptional && param.DefaultValue is not null
                ? $" (default: `{param.DefaultValue}`)"
                : "";
            lines.Add($"| `{param.Name}` | {LinkifyType(param.Type, typeLinks)} | {param.Doc}{defaultValue} |");
        }
        lines.Add("");
    }

    if (!string.IsNullOrEmpty(method.Returns))
    {
        lines.Add($"**Returns:** {method.Returns}");
        lines.Add("");
    }
}

string GenerateNamespaceIndex(
    string ns,
    List<TypeInfo> types,
    Dictionary<string, List<TypeInfo>> typesByName)
{
    var lines = new List<string>
    {
        "---",
        $"title: {JsonSerializer.Serialize(ns)}",
        "---",
        "",
        $"# {ns}",
        ""
    };

    var groups = new (string Heading, List<TypeInfo> Types)[]
    {
        ("Classes", types.Where(t => t.Kind == "class" && !t.Modifiers.Contains("static")).ToList()),
        ("Static Classes", types.Where(t => t.Kind == "class" && t.Modifiers.Contains("static")).ToList()),
        ("Structs", types.Where(t => t.Kind == "struct").ToList()),
        ("Enums", types.Where(t => t.Kind == "enum").ToList()),
        ("Interfaces", types.Where(t => t.Kind == "interface").ToList())
    };

    foreach (var (heading, groupTypes) in groups)
    {
        if (groupTypes.Count == 0)
            continue;

        lines.Add($"## {heading}");
        lines.Add("");
        lines.Add("| Type | Description |");
        lines.Add("|------|-------------|");
        foreach (var type in groupTypes)
        {
            var displayName = EscapeHtml(TypeDisplayName(type, typesByName));
            lines.Add($"| [{displayName}](./{TypeSlug(type, typesByName)}.md) | {type.Summary} |");
        }
        lines.Add("");
    }

    return string.Join("\n", lines);
}

string GenerateApiIndex(Dictionary<string, NamespaceInfo> namespaces)
{
    var lines = new List<string>
    {
        "---",
        "title: API Reference",
        "---",
        "",
        "# API Reference",
        ""
    };

    foreach (var (ns, info) in namespaces.OrderBy(p => p.Key, StringComparer.Ordinal))
    {
        var slug = SlugifyNamespace(ns);
        var classes = info.Types.Count(t => t.Kind == "class");
        var structs = info.Types.Count(t => t.Kind == "struct");
        var enums = info.Types.Count(t => t.Kind == "enum");
        var interfaces = info.Types.Count(t => t.Kind == "interface");

        var parts = new List<string>();
        if (classes > 0) parts.Add($"{classes} classes");
        if (structs > 0) parts.Add($"{structs} structs");
        if (enums > 0) parts.Add($"{enums} enums");
        if (interfaces > 0) parts.Add($"{interfaces} interfaces");

        lines.Add($"## [{ns}](./{slug}/)");
        lines.Add("");
        lines.Add(string.Join(", ", parts));
        lines.Add("");
    }

    return string.Join("\n", lines);
}

List<SidebarItem> GenerateSidebar(
    Dictionary<string, NamespaceInfo> namespaces,
    Dictionary<string, List<TypeInfo>> typesByName)
{
    var items = new List<SidebarItem>
    {
        new() { Text = "API Reference", Link = "/api/" }
    };

    foreach (var (ns, info) in namespaces.OrderBy(p => p.Key, StringComparer.Ordinal))
    {
        var slug = SlugifyNamespace(ns);
        var nsItem = new SidebarItem
        {
            Text = ns,
            Link = $"/api/{slug}/",
            Collapsed = false,
            Items = []
        };

        var groups = new (string Heading, List<TypeInfo> Types)[]
        {
            ("Classes", info.Types.Where(t => t.Kind == "class").ToList()),
            ("Structs", info.Types.Where(t => t.Kind == "struct").ToList()),
            ("Enums", info.Types.Where(t => t.Kind == "enum").ToList()),
            ("Interfaces", info.Types.Where(t => t.Kind == "interface").ToList())
        };

        foreach (var (heading, types) in groups)
        {
            if (types.Count == 0)
                continue;

            nsItem.Items.Add(new SidebarItem
            {
                Text = heading,
                Collapsed = true,
                Items = types.Select(t => new SidebarItem
                {
                    Text = TypeDisplayName(t, typesByName),
                    Link = $"/api/{slug}/{TypeSlug(t, typesByName)}"
                }).ToList()
            });
        }

        items.Add(nsItem);
    }

    return items;
}

// --- Data model ---

}

class DocEntry
{
    public string Summary { get; set; } = "";
    public string Remarks { get; set; } = "";
    public string Returns { get; set; } = "";
    public Dictionary<string, string> Params { get; set; } = [];
}

class ApiMetadata
{
    [JsonPropertyName("namespaces")]
    public Dictionary<string, NamespaceInfo> Namespaces { get; set; } = [];
}

class NamespaceInfo
{
    [JsonPropertyName("types")]
    public List<TypeInfo> Types { get; set; } = [];
}

class TypeInfo
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("fullName")] public string FullName { get; set; } = "";
    [JsonPropertyName("kind")] public string Kind { get; set; } = "";
    [JsonPropertyName("modifiers")] public List<string> Modifiers { get; set; } = [];
    [JsonPropertyName("baseType")] public string? BaseType { get; set; }
    [JsonPropertyName("interfaces")] public List<string> Interfaces { get; set; } = [];
    [JsonPropertyName("summary")] public string Summary { get; set; } = "";
    [JsonPropertyName("remarks")] public string Remarks { get; set; } = "";
    [JsonPropertyName("properties")] public List<PropertyInfo2> Properties { get; set; } = [];
    [JsonPropertyName("methods")] public List<MethodInfo2> Methods { get; set; } = [];
    [JsonPropertyName("fields")] public List<FieldInfo2> Fields { get; set; } = [];
    [JsonPropertyName("events")] public List<EventInfo2> Events { get; set; } = [];
    [JsonPropertyName("enumValues")] public List<EnumValueInfo> EnumValues { get; set; } = [];
}

class PropertyInfo2
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("type")] public string Type { get; set; } = "";
    [JsonPropertyName("hasGet")] public bool HasGet { get; set; }
    [JsonPropertyName("hasSet")] public bool HasSet { get; set; }
    [JsonPropertyName("summary")] public string Summary { get; set; } = "";
    [JsonPropertyName("isStatic")] public bool IsStatic { get; set; }
}

class MethodInfo2
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("returnType")] public string ReturnType { get; set; } = "";
    [JsonPropertyName("isStatic")] public bool IsStatic { get; set; }
    [JsonPropertyName("parameters")] public List<ParameterInfo2> Parameters { get; set; } = [];
    [JsonPropertyName("summary")] public string Summary { get; set; } = "";
    [JsonPropertyName("returns")] public string Returns { get; set; } = "";
    [JsonPropertyName("declaredIn")] public string DeclaredIn { get; set; } = "";
}

class ParameterInfo2
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("type")] public string Type { get; set; } = "";
    [JsonPropertyName("doc")] public string Doc { get; set; } = "";
    [JsonPropertyName("isOptional")] public bool IsOptional { get; set; }
    [JsonPropertyName("defaultValue")] public string? DefaultValue { get; set; }
}

class FieldInfo2
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("type")] public string Type { get; set; } = "";
    [JsonPropertyName("summary")] public string Summary { get; set; } = "";
    [JsonPropertyName("isStatic")] public bool IsStatic { get; set; }
    [JsonPropertyName("isReadOnly")] public bool IsReadOnly { get; set; }
}

class EventInfo2
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("type")] public string Type { get; set; } = "";
    [JsonPropertyName("summary")] public string Summary { get; set; } = "";
}

class EnumValueInfo
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("value")] public long Value { get; set; }
    [JsonPropertyName("summary")] public string Summary { get; set; } = "";
}

class SidebarItem
{
    [JsonPropertyName("text")] public string Text { get; set; } = "";
    [JsonPropertyName("link")] public string? Link { get; set; }
    [JsonPropertyName("collapsed")] public bool? Collapsed { get; set; }
    [JsonPropertyName("items")] public List<SidebarItem>? Items { get; set; }
}

[JsonSerializable(typeof(ApiMetadata))]
[JsonSerializable(typeof(List<SidebarItem>))]
[JsonSourceGenerationOptions(
    WriteIndented = true,
    DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull)]
partial class JsonContext : JsonSerializerContext;
