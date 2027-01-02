// The task half of the leaf generator. A class marked [BehaviorTaskType] declares a
// reusable behavior leaf once: the public constructor parameters of its configuration
// record are its fields, a parameter without a default is required, and from that one
// declaration come the registration below and the manifest row the editor reads.

using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Globalization;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    public partial class LeafBindingGenerator
    {
        private const string TaskTypeAttributeName = "BehaviorTaskTypeAttribute";
        private const string TaskTypeAttributeMetadataName = "Acacia.Engine.Behavior.BehaviorTaskTypeAttribute";
        private const string TaskBaseName = "BehaviorTask";

        // Mirrors NATIVE_TASK_PREFIX of acacia-behavior: ids under it name the engine's native tasks.
        private const string EngineTaskPrefix = "acacia.";

        private const string TaskFieldType = "global::Acacia.Engine.CompilerServices.BehaviorTaskField";
        private const string TaskTypeType = "global::Acacia.Engine.CompilerServices.BehaviorTaskType";
        private const string TaskRegistryType = "global::Acacia.Engine.CompilerServices.BehaviorTaskRegistry";

        private static readonly DiagnosticDescriptor InvalidTaskTypeRule = TaskRule(
            "ACACIA204",
            "Invalid behavior task type"
        );

        private static readonly DiagnosticDescriptor InvalidTaskIdRule = TaskRule(
            "ACACIA205",
            "Invalid or duplicate behavior task identifier"
        );

        private static readonly DiagnosticDescriptor InvalidTaskConfigRule = TaskRule(
            "ACACIA206",
            "Invalid behavior task configuration"
        );

        private static readonly DiagnosticDescriptor UnsupportedTaskFieldRule = TaskRule(
            "ACACIA207",
            "Unsupported behavior task configuration field"
        );

        private static readonly DiagnosticDescriptor InvalidTaskDefaultRule = TaskRule(
            "ACACIA208",
            "Invalid behavior task configuration default"
        );

        private static readonly DiagnosticDescriptor ReservedTaskIdRule = TaskRule(
            "ACACIA209",
            "Reserved behavior task identifier"
        );

        private static DiagnosticDescriptor TaskRule(string id, string title) =>
            new DiagnosticDescriptor(
                id: id,
                title: title,
                messageFormat: "{0}",
                category: "Acacia.Behavior",
                defaultSeverity: DiagnosticSeverity.Error,
                isEnabledByDefault: true
            );

        private static void InitializeTaskTypes(
            IncrementalGeneratorInitializationContext context,
            IncrementalValueProvider<ImmutableArray<LeafClassInfo?>> leafClasses
        )
        {
            IncrementalValuesProvider<TaskTypeInfo?> taskTypes = context
                .SyntaxProvider.ForAttributeWithMetadataName(
                    TaskTypeAttributeMetadataName,
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetTaskTypeInfo(ctx)
                )
                .Where(static info => info != null);

            context.RegisterSourceOutput(leafClasses.Combine(taskTypes.Collect()), static (spc, input) =>
            {
                List<TaskTypeInfo> tasks = SoundTaskTypes(spc, input.Right);
                if (tasks.Count > 0)
                {
                    spc.AddSource(
                        "BehaviorTaskRegistration.g.cs",
                        SourceText.From(BuildTaskRegistration(tasks), Encoding.UTF8)
                    );
                }

                spc.AddSource(
                    "BehaviorTaskManifest.g.cs",
                    SourceText.From(BuildTaskManifest(tasks, MergeLeafClasses(input.Left)), Encoding.UTF8)
                );
            });
        }

        /// <summary>Reports every problem and returns the task types worth emitting, ordered by identifier.</summary>
        private static List<TaskTypeInfo> SoundTaskTypes(
            SourceProductionContext spc,
            ImmutableArray<TaskTypeInfo?> items
        )
        {
            List<TaskTypeInfo> sound = new List<TaskTypeInfo>();
            IEnumerable<IGrouping<string, TaskTypeInfo>> byId = items
                .Where(static item => item != null)
                .Select(static item => item!)
                .GroupBy(static item => item.Id, StringComparer.Ordinal)
                .OrderBy(static group => group.Key, StringComparer.Ordinal);
            foreach (IGrouping<string, TaskTypeInfo> sameId in byId)
            {
                TaskTypeInfo[] declarations = sameId.ToArray();
                foreach (TaskTypeInfo declaration in declarations)
                {
                    foreach (Diagnostic diagnostic in declaration.Diagnostics)
                        spc.ReportDiagnostic(diagnostic);
                    if (declarations.Length > 1)
                    {
                        spc.ReportDiagnostic(
                            Diagnostic.Create(
                                InvalidTaskIdRule,
                                declaration.Location,
                                $"Task type identifier '{declaration.Id}' is declared more than once in this assembly. "
                                    + "Each [BehaviorTaskType] needs its own stable identifier."
                            )
                        );
                    }
                }

                if (declarations.Length == 1 && declarations[0].Diagnostics.Count == 0)
                    sound.Add(declarations[0]);
            }

            return sound;
        }

        private static TaskTypeInfo? GetTaskTypeInfo(GeneratorAttributeSyntaxContext ctx)
        {
            if (ctx.TargetSymbol is not INamedTypeSymbol symbol)
                return null;
            AttributeData? attribute = ctx.Attributes.FirstOrDefault(static candidate =>
                GeneratorTypes.IsEngineType(candidate.AttributeClass, BehaviorNamespace, TaskTypeAttributeName)
            );
            if (attribute == null)
                return null;

            Location location = ((ClassDeclarationSyntax)ctx.TargetNode).Identifier.GetLocation();
            string id =
                attribute.ConstructorArguments.Length == 1
                && attribute.ConstructorArguments[0].Value is string declaredId
                    ? declaredId
                    : string.Empty;
            string? category = null;
            string? tooltip = null;
            foreach (KeyValuePair<string, TypedConstant> named in attribute.NamedArguments)
            {
                if (named.Key == "Category")
                    category = named.Value.Value as string;
                else if (named.Key == "Tooltip")
                    tooltip = named.Value.Value as string;
            }

            TaskTypeInfo info = new TaskTypeInfo(
                id,
                CodeName(symbol),
                DisplayName(symbol),
                symbol.Name,
                category,
                tooltip,
                location
            );
            if (!IsValidTaskId(id))
            {
                info.Diagnostics.Add(
                    Diagnostic.Create(
                        InvalidTaskIdRule,
                        location,
                        $"Task type identifier '{id}' on '{symbol.Name}' is invalid. Use letters, digits, '_', '.' and "
                            + "'-', not starting with '.' or '-'."
                    )
                );
            }

            if (id.StartsWith(EngineTaskPrefix, StringComparison.Ordinal))
            {
                info.Diagnostics.Add(
                    Diagnostic.Create(
                        ReservedTaskIdRule,
                        location,
                        $"Task type identifier '{id}' on '{symbol.Name}' starts with '{EngineTaskPrefix}', which is "
                            + "reserved for the engine's own tasks. Start it with your game's name instead."
                    )
                );
            }

            if (!TryFindTaskBase(symbol, out ITypeSymbol? config))
            {
                info.Diagnostics.Add(
                    InvalidTaskType(
                        location,
                        $"'{symbol.Name}' is marked [BehaviorTaskType] and must derive from BehaviorTask or "
                            + "BehaviorTask<TConfig>."
                    )
                );
                return info;
            }

            string? shapeError = TaskShapeError(symbol);
            if (shapeError != null)
                info.Diagnostics.Add(InvalidTaskType(location, shapeError));
            if (config is INamedTypeSymbol namedConfig)
                ReadConfig(namedConfig, info);
            return info;
        }

        private static Diagnostic InvalidTaskType(Location location, string message) =>
            Diagnostic.Create(InvalidTaskTypeRule, location, message);

        // Mirrors BehaviorTaskType.IsValidId, so a bad identifier fails the build rather than the bind.
        private static bool IsValidTaskId(string id)
        {
            if (id.Length == 0 || id[0] == '.' || id[0] == '-')
                return false;
            foreach (char ch in id)
            {
                bool letterOrDigit = (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || (ch >= '0' && ch <= '9');
                if (!letterOrDigit && ch != '_' && ch != '.' && ch != '-')
                    return false;
            }

            return true;
        }

        private static bool TryFindTaskBase(INamedTypeSymbol symbol, out ITypeSymbol? config)
        {
            for (INamedTypeSymbol? current = symbol.BaseType; current != null; current = current.BaseType)
            {
                if (GeneratorTypes.IsEngineType(current.OriginalDefinition, BehaviorNamespace, TaskBaseName))
                {
                    config = current.TypeArguments.Length == 1 ? current.TypeArguments[0] : null;
                    return true;
                }
            }

            config = null;
            return false;
        }

        private static string? TaskShapeError(INamedTypeSymbol symbol)
        {
            if (symbol.IsAbstract)
                return $"Task type '{symbol.Name}' must not be abstract.";
            if (symbol.IsGenericType)
                return $"Task type '{symbol.Name}' must not be generic or nested in a generic type.";
            if (!IsReachableFromGeneratedCode(symbol))
                return $"Task type '{symbol.Name}' must be public or internal, as must every type containing it.";
            bool creatable = symbol.InstanceConstructors.Any(static constructor =>
                constructor.Parameters.Length == 0 && IsReachableAccessibility(constructor.DeclaredAccessibility)
            );
            return creatable
                ? null
                : $"Task type '{symbol.Name}' needs a parameterless public or internal constructor, because every "
                    + "activation creates a new instance.";
        }

        private static void ReadConfig(INamedTypeSymbol config, TaskTypeInfo info)
        {
            Location location = SourceLocation(config, info.Location);
            IMethodSymbol[] constructors = DeclaredPublicConstructors(config);
            if (!config.IsRecord || !config.IsValueType || !config.IsReadOnly)
            {
                info.Diagnostics.Add(
                    Diagnostic.Create(
                        InvalidTaskConfigRule,
                        location,
                        $"Configuration '{config.Name}' of task type '{info.SimpleName}' must be a readonly record "
                            + "struct."
                    )
                );
                return;
            }

            if (!IsReachableFromGeneratedCode(config))
            {
                info.Diagnostics.Add(
                    Diagnostic.Create(
                        InvalidTaskConfigRule,
                        location,
                        $"Configuration '{config.Name}' of task type '{info.SimpleName}' must be public or internal, "
                            + "as must every type containing it."
                    )
                );
                return;
            }

            if (constructors.Length != 1 || constructors[0].Parameters.Length == 0)
            {
                info.Diagnostics.Add(
                    Diagnostic.Create(
                        InvalidTaskConfigRule,
                        location,
                        $"Configuration '{config.Name}' of task type '{info.SimpleName}' must have exactly one public "
                            + "constructor with at least one parameter. A task without fields derives from "
                            + "BehaviorTask."
                    )
                );
                return;
            }

            info.ConfigCodeName = CodeName(config);
            foreach (IParameterSymbol parameter in constructors[0].Parameters)
            {
                TaskFieldInfo? field = ReadField(parameter, config, info);
                if (field != null)
                    info.Fields.Add(field);
            }

            ReadFieldAnnotations(constructors[0], config, info);
        }

        private static TaskFieldInfo? ReadField(IParameterSymbol parameter, INamedTypeSymbol config, TaskTypeInfo info)
        {
            Location location = SourceLocation(parameter, info.Location);
            string name = GeneratorStrings.Quote(parameter.Name);
            bool required = !parameter.HasExplicitDefaultValue;
            object? declared = required ? null : parameter.ExplicitDefaultValue;
            string requiredArgument = required ? "required: true" : "required: false";
            ITypeSymbol type = parameter.Type;
            TaskFieldInfo? Unsupported()
            {
                info.Diagnostics.Add(
                    Diagnostic.Create(
                        UnsupportedTaskFieldRule,
                        location,
                        $"Field '{parameter.Name}' of '{config.Name}' has unsupported type '{type.ToDisplayString()}'. "
                            + "Fields are by-value bool, int, float, string, non-[Flags] enum, AssetRef<T>, or a "
                            + "readonly record struct with one public uint constructor parameter."
                    )
                );
                return null;
            }

            if (parameter.RefKind != RefKind.None)
                return Unsupported();

            switch (type.SpecialType)
            {
                case SpecialType.System_Boolean:
                {
                    string text = declared is bool value && value ? "true" : "false";
                    return new TaskFieldInfo(
                        parameter.Name,
                        "bool",
                        required,
                        $"{TaskFieldType}.Bool({name}, {requiredArgument}{DefaultArgument(required, text)})",
                        $"reader.Bool({name})",
                        null,
                        text
                    );
                }
                case SpecialType.System_Int32:
                {
                    string text = (declared is int value ? value : 0).ToString(CultureInfo.InvariantCulture);
                    return new TaskFieldInfo(
                        parameter.Name,
                        "int",
                        required,
                        $"{TaskFieldType}.Int({name}, {requiredArgument}{DefaultArgument(required, text)})",
                        $"reader.Int({name})",
                        null,
                        text
                    );
                }
                case SpecialType.System_Single:
                {
                    float value = declared is float declaredValue ? declaredValue : 0f;
                    if (float.IsNaN(value) || float.IsInfinity(value))
                    {
                        info.Diagnostics.Add(
                            Diagnostic.Create(
                                InvalidTaskDefaultRule,
                                location,
                                $"Field '{parameter.Name}' of '{config.Name}' has a non-finite default."
                            )
                        );
                        return null;
                    }

                    string text = value.ToString("R", CultureInfo.InvariantCulture);
                    return new TaskFieldInfo(
                        parameter.Name,
                        "float",
                        required,
                        $"{TaskFieldType}.Float({name}, {requiredArgument}{DefaultArgument(required, text + "f")})",
                        $"reader.Float({name})",
                        null,
                        text
                    );
                }
                case SpecialType.System_String:
                {
                    string? value = declared as string;
                    string code = GeneratorStrings.Quote(value);
                    return new TaskFieldInfo(
                        parameter.Name,
                        "string",
                        required,
                        $"{TaskFieldType}.String({name}, {requiredArgument}{DefaultArgument(required, code)})",
                        $"reader.String({name})!",
                        null,
                        value == null ? "null" : GeneratorStrings.JsonString(value)
                    );
                }
            }

            if (type is not INamedTypeSymbol named || !IsReachableFromGeneratedCode(named))
                return Unsupported();
            if (named.TypeKind == TypeKind.Enum)
                return ReadEnumField(parameter, named, config, info, location, requiredArgument, Unsupported);
            if (IsAssetRef(named))
            {
                ITypeSymbol assetType = named.TypeArguments[0];
                if (assetType is not INamedTypeSymbol namedAsset || !IsReachableFromGeneratedCode(namedAsset))
                    return Unsupported();
                string assetCode = CodeName(assetType);
                return new TaskFieldInfo(
                    parameter.Name,
                    "assetRef",
                    required,
                    $"{TaskFieldType}.AssetRef<{assetCode}>({name}, {requiredArgument})",
                    $"reader.AssetRef<{assetCode}>({name})",
                    $"\"assetType\":{GeneratorStrings.JsonString(DescriptorKeys.AssetKey(namedAsset))}",
                    "null"
                );
            }

            if (GeneratorTypes.IsEngineType(named, "Acacia.Engine.Curves", "Ease"))
            {
                string defArg = required ? string.Empty : ", defaultValue: \"Linear\"";
                string parseExpr =
                    $"global::Acacia.Engine.Curves.Ease.TryFromName(reader.String({name}), "
                    + $"out var __ease_{parameter.Name}) "
                    + $"? __ease_{parameter.Name} "
                    + ": throw new global::System.InvalidOperationException(\"Unknown Ease curve.\")";
                return new TaskFieldInfo(
                    parameter.Name,
                    "string",
                    required,
                    $"{TaskFieldType}.String({name}, {requiredArgument}{defArg})",
                    parseExpr,
                    null,
                    GeneratorStrings.JsonString("Linear")
                );
            }

            if (IsIdentifierType(named))
            {
                return new TaskFieldInfo(
                    parameter.Name,
                    "identifier",
                    required,
                    $"{TaskFieldType}.Identifier({name}, {requiredArgument})",
                    $"new {CodeName(named)}(reader.Identifier({name}))",
                    $"\"identifierType\":{GeneratorStrings.JsonString(DisplayName(named))}",
                    "0"
                );
            }

            return Unsupported();
        }

        private static TaskFieldInfo? ReadEnumField(
            IParameterSymbol parameter,
            INamedTypeSymbol type,
            INamedTypeSymbol config,
            TaskTypeInfo info,
            Location location,
            string requiredArgument,
            Func<TaskFieldInfo?> unsupported
        )
        {
            if (
                type.GetAttributes()
                    .Any(static attribute => attribute.AttributeClass?.ToDisplayString() == "System.FlagsAttribute")
            )
            {
                return unsupported();
            }

            IFieldSymbol[] members = type.GetMembers()
                .OfType<IFieldSymbol>()
                .Where(static member => member.IsConst && member.HasConstantValue)
                .ToArray();
            if (members.Length == 0)
                return unsupported();

            string name = GeneratorStrings.Quote(parameter.Name);
            string memberList = string.Join(", ", members.Select(static member => GeneratorStrings.Quote(member.Name)));
            string defaultArgument = string.Empty;
            string? defaultName = null;
            if (parameter.HasExplicitDefaultValue)
            {
                // `= default` reaches here as null: the zero value.
                decimal declared =
                    parameter.ExplicitDefaultValue == null
                        ? 0m
                        : Convert.ToDecimal(parameter.ExplicitDefaultValue, CultureInfo.InvariantCulture);
                IFieldSymbol? match = members.FirstOrDefault(member =>
                    Convert.ToDecimal(member.ConstantValue, CultureInfo.InvariantCulture) == declared
                );
                if (match == null)
                {
                    info.Diagnostics.Add(
                        Diagnostic.Create(
                            InvalidTaskDefaultRule,
                            location,
                            $"Field '{parameter.Name}' of '{config.Name}' defaults to a value no member of '{type.Name}"
                                + "' has. Enum values travel as member names."
                        )
                    );
                    return null;
                }

                defaultName = match.Name;
                defaultArgument = $", defaultValue: {GeneratorStrings.Quote(defaultName)}";
            }

            string typeCode = CodeName(type);
            string arms = string.Join(
                ", ",
                members.Select(member => $"{GeneratorStrings.Quote(member.Name)} => {typeCode}.@{member.Name}")
            );
            string values = string.Join(",", members.Select(static member => GeneratorStrings.JsonString(member.Name)));
            return new TaskFieldInfo(
                parameter.Name,
                "choice",
                !parameter.HasExplicitDefaultValue,
                $"{TaskFieldType}.Choice({name}, {requiredArgument}, new string[] {{ {memberList} }}{defaultArgument})",
                $"reader.EnumName({name}) switch {{ {arms}, _ => throw new global::System."
                    + $"InvalidOperationException({GeneratorStrings.Quote("Unknown member of " + type.Name + ".")}) }}",
                $"\"enumType\":{GeneratorStrings.JsonString(DisplayName(type))},\"values\":[{values}]",
                defaultName == null ? "null" : GeneratorStrings.JsonString(defaultName)
            );
        }

        private static string DefaultArgument(bool required, string code) =>
            required ? string.Empty : $", defaultValue: {code}";

        private static bool IsAssetRef(INamedTypeSymbol type) =>
            type.TypeArguments.Length == 1 && GeneratorTypes.IsExactEngineType(type, "AssetRef");

        // An identifier is a typed uint: authored as a number, handed to the task as its own type.
        private static bool IsIdentifierType(INamedTypeSymbol type)
        {
            if (!type.IsRecord || !type.IsValueType || !type.IsReadOnly)
                return false;
            IMethodSymbol[] constructors = DeclaredPublicConstructors(type);
            return constructors.Length == 1
                && constructors[0].Parameters.Length == 1
                && constructors[0].Parameters[0].RefKind == RefKind.None
                && constructors[0].Parameters[0].Type.SpecialType == SpecialType.System_UInt32;
        }

        private static IMethodSymbol[] DeclaredPublicConstructors(INamedTypeSymbol type) =>
            type
                .InstanceConstructors.Where(static constructor =>
                    !constructor.IsImplicitlyDeclared && constructor.DeclaredAccessibility == Accessibility.Public
                )
                .ToArray();

        private static bool IsReachableFromGeneratedCode(INamedTypeSymbol type)
        {
            for (INamedTypeSymbol? current = type; current != null; current = current.ContainingType)
            {
                if (!IsReachableAccessibility(current.DeclaredAccessibility))
                    return false;
            }

            return true;
        }

        private static bool IsReachableAccessibility(Accessibility accessibility) =>
            accessibility == Accessibility.Public
            || accessibility == Accessibility.Internal
            || accessibility == Accessibility.ProtectedOrInternal;

        private static Location SourceLocation(ISymbol symbol, Location fallback) =>
            symbol.Locations.FirstOrDefault(static location => location.IsInSource) ?? fallback;

        private static string CodeName(ITypeSymbol type) =>
            type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);

        private static string DisplayName(ITypeSymbol type) => CodeName(type).Replace("global::", string.Empty);

        private static string BuildTaskRegistration(IReadOnlyList<TaskTypeInfo> tasks)
        {
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Generated");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class BehaviorTaskRegistration");
            sb.AppendLine("    {");
            sb.AppendLine("        [global::System.Runtime.CompilerServices.ModuleInitializer]");
            sb.AppendLine("        internal static void Register()");
            sb.AppendLine("        {");
            sb.AppendLine(
                "            if (global::Acacia.Engine.CompilerServices.ScriptRuntime.IsInEditorPluginContext)"
            );
            sb.AppendLine("                return;");
            foreach (TaskTypeInfo task in tasks)
            {
                sb.AppendLine($"            {TaskRegistryType}.Register(");
                if (task.ConfigCodeName == null)
                {
                    sb.AppendLine($"                {TaskTypeType}.Of<{task.CodeName}>(");
                    sb.AppendLine($"                    {GeneratorStrings.Quote(task.Id)},");
                }
                else
                {
                    sb.AppendLine($"                {TaskTypeType}.Of<{task.CodeName}, {task.ConfigCodeName}>(");
                    sb.AppendLine($"                    {GeneratorStrings.Quote(task.Id)},");
                    sb.AppendLine($"                    new {TaskFieldType}[]");
                    sb.AppendLine("                    {");
                    foreach (TaskFieldInfo field in task.Fields)
                        sb.AppendLine($"                        {field.Declaration},");
                    sb.AppendLine("                    },");
                    string reads = string.Join(", ", task.Fields.Select(static field => field.Read));
                    sb.AppendLine($"                    static reader => new {task.ConfigCodeName}({reads}),");
                }

                sb.AppendLine($"                    static () => new {task.CodeName}()));");
            }

            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private sealed class TaskFieldInfo
        {
            public TaskFieldInfo(
                string name,
                string kind,
                bool required,
                string declaration,
                string read,
                string? manifestDetail,
                string manifestDefault
            )
            {
                Name = name;
                Kind = kind;
                Required = required;
                Declaration = declaration;
                Read = read;
                ManifestDetail = manifestDetail;
                ManifestDefault = manifestDefault;
            }

            public string Name { get; }
            public string Kind { get; }
            public bool Required { get; }

            /// <summary>The expression declaring this field to the runtime.</summary>
            public string Declaration { get; }

            /// <summary>The constructor argument decoding this field from a reader.</summary>
            public string Read { get; }

            /// <summary>Manifest properties only this field's kind carries, as JSON members.</summary>
            public string? ManifestDetail { get; }

            /// <summary>The default as a JSON value; a required field never writes it.</summary>
            public string ManifestDefault { get; }

            /// <summary>What the field declares beyond its type, as JSON members.</summary>
            public List<string> ManifestAnnotations { get; } = new List<string>();
        }

        private sealed class TaskTypeInfo
        {
            public TaskTypeInfo(
                string id,
                string codeName,
                string fullName,
                string simpleName,
                string? category,
                string? tooltip,
                Location location
            )
            {
                Id = id;
                CodeName = codeName;
                FullName = fullName;
                SimpleName = simpleName;
                Category = category;
                Tooltip = tooltip;
                Location = location;
            }

            public string Id { get; }
            public string CodeName { get; }
            public string FullName { get; }
            public string SimpleName { get; }
            public string? Category { get; }
            public string? Tooltip { get; }
            public Location Location { get; }
            public string? ConfigCodeName { get; set; }
            public List<TaskFieldInfo> Fields { get; } = new List<TaskFieldInfo>();
            public List<Diagnostic> Diagnostics { get; } = new List<Diagnostic>();
        }
    }
}
