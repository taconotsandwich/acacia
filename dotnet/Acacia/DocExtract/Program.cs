using System.Reflection;
using System.Globalization;
using System.ComponentModel;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Xml.Linq;

var dllPath = "";
var xmlPath = "";
var outputPath = "";
var apiDir = "";

try
{
    for (int i = 0; i < args.Length; i++)
    {
        switch (args[i])
        {
            case "--dll": dllPath = RequireOptionValue(args, ref i, "--dll"); break;
            case "--xml": xmlPath = RequireOptionValue(args, ref i, "--xml"); break;
            case "--output": outputPath = RequireOptionValue(args, ref i, "--output"); break;
            case "--api-dir": apiDir = RequireOptionValue(args, ref i, "--api-dir"); break;
            default:
                Console.Error.WriteLine($"Unknown argument: {args[i]}");
                PrintUsage();
                return 1;
        }
    }
}
catch (ArgumentException ex)
{
    Console.Error.WriteLine(ex.Message);
    PrintUsage();
    return 1;
}

if (string.IsNullOrEmpty(dllPath) || string.IsNullOrEmpty(xmlPath) || string.IsNullOrEmpty(outputPath))
{
    PrintUsage();
    return 1;
}

if (!File.Exists(dllPath)) { Console.Error.WriteLine($"DLL not found: {dllPath}"); return 1; }
if (!File.Exists(xmlPath)) { Console.Error.WriteLine($"XML not found: {xmlPath}"); return 1; }

var xmlDocs = ParseXmlDocs(xmlPath);
var assembly = Assembly.LoadFrom(Path.GetFullPath(dllPath));

var excludedTypes = new HashSet<string>
{
    "NativeMethods", "LayoutAssertions", "LayoutHashes", "FfiTypes",
    "ScriptRegistration", "ScriptFactory", "DataRegistration", "StatusCode"
};

var namespaces = new Dictionary<string, NamespaceInfo>();

foreach (var type in assembly.GetExportedTypes())
{
    if (type.Namespace is null) continue;
    if (!type.Namespace.StartsWith("Acacia.Engine")) continue;
    if (excludedTypes.Contains(type.Name)) continue;
    if (type.Name.StartsWith("Ffi") && type.Name != "FfiRenderMode") continue;
    if (type.GetCustomAttributes().Any(a => a.GetType().Name == "CompilerGeneratedAttribute")) continue;
    if (IsEditorHidden(type)) continue;

    if (!namespaces.TryGetValue(type.Namespace, out var ns))
    {
        ns = new NamespaceInfo { Types = [] };
        namespaces[type.Namespace] = ns;
    }

    ns.Types.Add(ExtractType(type, xmlDocs));
}

foreach (var ns in namespaces.Values)
    ns.Types.Sort((a, b) => string.Compare(a.Name, b.Name, StringComparison.Ordinal));

var result = new ApiMetadata { Namespaces = namespaces };
var json = JsonSerializer.Serialize(result, JsonContext.Default.ApiMetadata);

var outputDir = Path.GetDirectoryName(outputPath);
if (!string.IsNullOrEmpty(outputDir)) Directory.CreateDirectory(outputDir);
File.WriteAllText(outputPath, json);

Console.WriteLine($"Wrote {outputPath}");
var totalTypes = namespaces.Values.Sum(n => n.Types.Count);
Console.WriteLine($"  {namespaces.Count} namespaces, {totalTypes} types");
if (!string.IsNullOrEmpty(apiDir))
{
    var totalFiles = GenerateApiDocs(result, apiDir);
    Console.WriteLine($"Generated {totalFiles} files in {apiDir}");
}

return 0;

// --- Extraction ---

static string RequireOptionValue(string[] args, ref int index, string option)
{
    if (index + 1 >= args.Length)
        throw new ArgumentException($"{option} requires a value.");
    var value = args[++index];
    if (string.IsNullOrWhiteSpace(value) || value.StartsWith("--", StringComparison.Ordinal))
        throw new ArgumentException($"{option} requires a non-empty value.");
    return value;
}

static void PrintUsage()
{
    Console.Error.WriteLine("Usage: docextract --dll <path> --xml <path> --output <path> [--api-dir <path>]");
}

TypeInfo ExtractType(Type type, Dictionary<string, DocEntry> docs)
{
    var docKey = DocKey(type);
    docs.TryGetValue(docKey, out var typeDoc);

    var kind = type.IsEnum ? "enum"
        : type.IsValueType ? "struct"
        : type.IsInterface ? "interface"
        : "class";

    var modifiers = new List<string>();
    if (type.IsAbstract && type.IsSealed) modifiers.Add("static");
    else
    {
        if (type.IsAbstract && !type.IsInterface) modifiers.Add("abstract");
        if (type.IsSealed && !type.IsValueType) modifiers.Add("sealed");
    }

    var baseType = type.BaseType is { } bt && bt != typeof(object) && bt != typeof(ValueType) && bt != typeof(Enum)
        ? FormatTypeName(bt) : null;

    var interfaces = type.GetInterfaces()
        .Where(i => i.IsPublic && !i.Namespace?.StartsWith("System") == true)
        .Select(i => FormatTypeName(i))
        .ToList();

    var info = new TypeInfo
    {
        Name = FormatTypeName(type, qualified: false),
        FullName = type.FullName ?? type.Name,
        Kind = kind,
        Modifiers = modifiers,
        BaseType = baseType,
        Interfaces = interfaces,
        Summary = typeDoc?.Summary ?? "",
        Remarks = typeDoc?.Remarks ?? "",
        Properties = [],
        Methods = [],
        Fields = [],
        Events = [],
        EnumValues = []
    };

    if (type.IsEnum)
    {
        foreach (var field in type.GetFields(BindingFlags.Public | BindingFlags.Static))
        {
            var fKey = DocKeyField(type, field);
            docs.TryGetValue(fKey, out var fDoc);
            info.EnumValues.Add(new EnumValueInfo
            {
                Name = field.Name,
                Value = Convert.ToInt64(field.GetRawConstantValue()),
                Summary = fDoc?.Summary ?? ""
            });
        }
        return info;
    }

    var flags = BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly;

    foreach (var prop in type.GetProperties(flags))
    {
        if (IsCompilerGenerated(prop)) continue;
        if (IsEditorHidden(prop)) continue;
        var pKey = DocKeyProp(type, prop);
        docs.TryGetValue(pKey, out var pDoc);
        info.Properties.Add(new PropertyInfo2
        {
            Name = prop.Name,
            Type = FormatTypeName(prop.PropertyType),
            HasGet = prop.GetMethod?.IsPublic == true,
            HasSet = prop.SetMethod?.IsPublic == true,
            Summary = pDoc?.Summary ?? "",
            IsStatic = prop.GetMethod?.IsStatic == true || prop.SetMethod?.IsStatic == true
        });
    }

    foreach (var method in type.GetMethods(flags))
    {
        if (method.IsSpecialName) continue;
        if (IsCompilerGenerated(method)) continue;
        if (IsEditorHidden(method)) continue;

        var mKey = DocKeyMethod(type, method);
        docs.TryGetValue(mKey, out var mDoc);

        var parameters = method.GetParameters().Select(p =>
        {
            var paramDoc = mDoc?.Params.GetValueOrDefault(p.Name ?? "") ?? "";
            return new ParameterInfo2
            {
                Name = p.Name ?? "",
                Type = FormatParameterType(p),
                Doc = paramDoc,
                IsOptional = p.IsOptional,
                DefaultValue = p.HasDefaultValue ? FormatDefault(p.DefaultValue, p.ParameterType) : null
            };
        }).ToList();

        info.Methods.Add(new MethodInfo2
        {
            Name = FormatMethodName(method),
            ReturnType = method.ReturnType == typeof(void) ? "void" : FormatTypeName(method.ReturnType),
            IsStatic = method.IsStatic,
            Parameters = parameters,
            Summary = mDoc?.Summary ?? "",
            Returns = mDoc?.Returns ?? "",
            DeclaredIn = FormatTypeName(type, qualified: false)
        });
    }

    foreach (var field in type.GetFields(flags))
    {
        if (IsCompilerGenerated(field)) continue;
        if (IsEditorHidden(field)) continue;
        var fKey = DocKeyField(type, field);
        docs.TryGetValue(fKey, out var fDoc);
        info.Fields.Add(new FieldInfo2
        {
            Name = field.Name,
            Type = FormatTypeName(field.FieldType),
            Summary = fDoc?.Summary ?? "",
            IsStatic = field.IsStatic,
            IsReadOnly = field.IsInitOnly
        });
    }

    foreach (var evt in type.GetEvents(flags))
    {
        if (IsEditorHidden(evt)) continue;
        var eKey = $"E:{type.FullName}.{evt.Name}";
        docs.TryGetValue(eKey, out var eDoc);
        info.Events.Add(new EventInfo2
        {
            Name = evt.Name ?? "",
            Type = evt.EventHandlerType is { } ht ? FormatTypeName(ht) : "",
            Summary = eDoc?.Summary ?? ""
        });
    }

    return info;
}

// --- XML doc parsing ---

Dictionary<string, DocEntry> ParseXmlDocs(string path)
{
    var result = new Dictionary<string, DocEntry>();
    var doc = XDocument.Load(path);
    var members = doc.Descendants("member");

    foreach (var member in members)
    {
        var name = member.Attribute("name")?.Value;
        if (name is null) continue;

        var entry = new DocEntry
        {
            Summary = GetElementText(member, "summary"),
            Remarks = GetElementText(member, "remarks"),
            Returns = GetElementText(member, "returns"),
            Params = []
        };

        foreach (var param in member.Elements("param"))
        {
            var paramName = param.Attribute("name")?.Value;
            if (paramName is not null)
                entry.Params[paramName] = CleanXmlText(param);
        }

        result[name] = entry;
    }

    return result;
}

string GetElementText(XElement parent, string tag)
{
    var el = parent.Element(tag);
    return el is not null ? CleanXmlText(el) : "";
}

string CleanXmlText(XElement el)
{
    using var reader = el.CreateReader();
    reader.MoveToContent();
    var inner = reader.ReadInnerXml();

    inner = inner.Replace("<see cref=\"T:", "<see cref=\"")
                 .Replace("<see cref=\"P:", "<see cref=\"")
                 .Replace("<see cref=\"M:", "<see cref=\"")
                 .Replace("<see cref=\"F:", "<see cref=\"")
                 .Replace("<see cref=\"E:", "<see cref=\"");

    inner = System.Text.RegularExpressions.Regex.Replace(
        inner, @"<see cref=""([^""]*)""\s*/>",
        m =>
        {
            var cref = m.Groups[1].Value;
            var lastDot = cref.LastIndexOf('.');
            return lastDot >= 0 ? $"`{cref[(lastDot + 1)..]}`" : $"`{cref}`";
        });

    inner = System.Text.RegularExpressions.Regex.Replace(inner, @"<c>(.*?)</c>", "`$1`");
    inner = System.Text.RegularExpressions.Regex.Replace(inner, @"<paramref name=""([^""]*)""\s*/>", "`$1`");
    inner = System.Text.RegularExpressions.Regex.Replace(inner, @"<typeparamref name=""([^""]*)""\s*/>", "`$1`");

    inner = System.Text.RegularExpressions.Regex.Replace(inner, @"<[^>]+>", "");

    var lines = inner.Split('\n').Select(l => l.Trim());
    return string.Join(" ", lines).Trim();
}

// --- Doc key helpers ---

string DocKey(Type type) => $"T:{type.FullName}";

string DocKeyProp(Type type, PropertyInfo prop) => $"P:{type.FullName}.{prop.Name}";

string DocKeyField(Type type, FieldInfo field) => $"F:{type.FullName}.{field.Name}";

string DocKeyMethod(Type type, MethodInfo method)
{
    var paramTypes = method.GetParameters()
        .Select(p => FormatDocParamType(p.ParameterType));
    var paramStr = string.Join(",", paramTypes);
    var name = method.IsGenericMethod
        ? $"{method.Name}``{method.GetGenericArguments().Length}"
        : method.Name;
    return paramStr.Length > 0
        ? $"M:{type.FullName}.{name}({paramStr})"
        : $"M:{type.FullName}.{name}";
}

string FormatDocParamType(Type t)
{
    if (t.IsByRef) return FormatDocParamType(t.GetElementType()!) + "@";
    if (t.IsPointer) return FormatDocParamType(t.GetElementType()!) + "*";
    if (t.IsGenericType)
    {
        var def = t.GetGenericTypeDefinition();
        var baseName = def.FullName?[..def.FullName.IndexOf('`')] ?? def.Name;
        var args = string.Join(",", t.GetGenericArguments().Select(FormatDocParamType));
        return $"{baseName}{{{args}}}";
    }
    if (t.IsGenericParameter) return $"``{t.GenericParameterPosition}";
    return t.FullName ?? t.Name;
}

// --- Type formatting ---

string FormatParameterType(ParameterInfo parameter)
{
    var type = parameter.ParameterType;
    if (!type.IsByRef)
        return FormatTypeName(type);

    var prefix = parameter.IsOut ? "out" : parameter.IsIn ? "in" : "ref";
    return $"{prefix} {FormatTypeName(type.GetElementType()!)}";
}

string FormatTypeName(Type t, bool qualified = true)
{
    if (t == typeof(void)) return "void";
    if (t == typeof(string)) return "string";
    if (t == typeof(bool)) return "bool";
    if (t == typeof(int)) return "int";
    if (t == typeof(uint)) return "uint";
    if (t == typeof(long)) return "long";
    if (t == typeof(ulong)) return "ulong";
    if (t == typeof(float)) return "float";
    if (t == typeof(double)) return "double";
    if (t == typeof(byte)) return "byte";
    if (t == typeof(sbyte)) return "sbyte";
    if (t == typeof(short)) return "short";
    if (t == typeof(ushort)) return "ushort";
    if (t == typeof(char)) return "char";
    if (t == typeof(decimal)) return "decimal";
    if (t == typeof(object)) return "object";
    if (t == typeof(nint)) return "nint";
    if (t == typeof(nuint)) return "nuint";

    if (t.IsByRef) return $"ref {FormatTypeName(t.GetElementType()!, qualified)}";
    if (t.IsPointer) return $"{FormatTypeName(t.GetElementType()!, qualified)}*";
    if (t.IsArray) return $"{FormatTypeName(t.GetElementType()!, qualified)}[]";

    if (Nullable.GetUnderlyingType(t) is { } underlying)
        return $"{FormatTypeName(underlying, qualified)}?";

    if (t.IsGenericType)
    {
        var name = t.Name.Contains('`') ? t.Name[..t.Name.IndexOf('`')] : t.Name;
        var args = string.Join(", ", t.GetGenericArguments().Select(a =>
            a.IsGenericParameter ? a.Name : FormatTypeName(a, qualified)));
        return $"{name}<{args}>";
    }

    return qualified ? (t.FullName ?? t.Name) : t.Name;
}

string FormatMethodName(MethodInfo method)
{
    if (!method.IsGenericMethod) return method.Name;
    var args = string.Join(", ", method.GetGenericArguments().Select(a => a.Name));
    return $"{method.Name}<{args}>";
}

string? FormatDefault(object? value, Type parameterType)
{
    if (value is null) return parameterType.IsValueType ? "default" : "null";
    if (value is bool b) return b ? "true" : "false";
    if (value is string s) return $"\"{s}\"";
    if (value is float f)
    {
        if (float.IsPositiveInfinity(f)) return "float.PositiveInfinity";
        if (float.IsNegativeInfinity(f)) return "float.NegativeInfinity";
        return f.ToString("R", CultureInfo.InvariantCulture);
    }
    if (value is double d)
    {
        if (double.IsPositiveInfinity(d)) return "double.PositiveInfinity";
        if (double.IsNegativeInfinity(d)) return "double.NegativeInfinity";
        return d.ToString("R", CultureInfo.InvariantCulture);
    }
    return Convert.ToString(value, CultureInfo.InvariantCulture);
}

bool IsCompilerGenerated(MemberInfo member) =>
    member.GetCustomAttributes().Any(a => a.GetType().Name == "CompilerGeneratedAttribute");

bool IsEditorHidden(MemberInfo member) =>
    member.GetCustomAttribute<EditorBrowsableAttribute>()?.State == EditorBrowsableState.Never;

// --- Markdown generation ---

int GenerateApiDocs(ApiMetadata metadata, string targetDir)
{
    var typesByName = new Dictionary<string, List<TypeInfo>>(StringComparer.Ordinal);
    var typeLinks = new Dictionary<string, string>(StringComparer.Ordinal);

    foreach (var info in metadata.Namespaces.Values)
    {
        foreach (var type in info.Types)
        {
            if (!typesByName.TryGetValue(type.Name, out var existing))
            {
                existing = [];
                typesByName[type.Name] = existing;
            }

            existing.Add(type);
        }
    }

    foreach (var (ns, info) in metadata.Namespaces)
    {
        var slug = SlugifyNamespace(ns);
        foreach (var type in info.Types)
        {
            var link = $"/api/{slug}/{TypeSlug(type, typesByName)}";
            typeLinks[type.FullName] = link;

            var sameNameTypes = typesByName.GetValueOrDefault(type.Name) ?? [];
            var topLevelTypes = sameNameTypes.Where(t => !t.FullName.Contains('+')).ToList();
            var isPreferredSimpleLink = sameNameTypes.Count == 1 ||
                (topLevelTypes.Count == 1 && topLevelTypes[0].FullName == type.FullName);
            if (isPreferredSimpleLink)
                typeLinks[type.Name] = link;
        }
    }

    if (Directory.Exists(targetDir))
        Directory.Delete(targetDir, recursive: true);

    var totalFiles = 0;
    foreach (var (ns, info) in metadata.Namespaces)
    {
        var slug = SlugifyNamespace(ns);
        var nsDir = Path.Combine(targetDir, slug);
        Directory.CreateDirectory(nsDir);

        File.WriteAllText(
            Path.Combine(nsDir, "index.md"),
            GenerateNamespaceIndex(ns, info.Types, typesByName));
        totalFiles++;

        foreach (var type in info.Types)
        {
            File.WriteAllText(
                Path.Combine(nsDir, $"{TypeSlug(type, typesByName)}.md"),
                GenerateTypePage(type, typesByName, typeLinks));
            totalFiles++;
        }
    }

    Directory.CreateDirectory(targetDir);
    File.WriteAllText(Path.Combine(targetDir, "index.md"), GenerateApiIndex(metadata.Namespaces));
    totalFiles++;

    var sidebar = GenerateSidebar(metadata.Namespaces, typesByName);
    var sidebarJson = JsonSerializer.Serialize(sidebar, JsonContext.Default.ListSidebarItem);
    File.WriteAllText(Path.Combine(targetDir, "_sidebar.json"), sidebarJson);
    totalFiles++;

    return totalFiles;
}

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
