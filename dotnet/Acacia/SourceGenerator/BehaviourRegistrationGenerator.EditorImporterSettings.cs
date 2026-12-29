// Reads the settings fields of an [AssetImporter] class, validates their types
// and inspector attributes against acacia-asset's ImporterSettingsSchema, and
// encodes the schema JSON emitted into EditorDeclarations.g.cs.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;
using Acacia.Shared;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private readonly struct NumericRange
        {
            public NumericRange(float min, float max)
            {
                Min = min;
                Max = max;
            }

            public float Min { get; }
            public float Max { get; }
        }

        private sealed class ImporterSettingFieldModel
        {
            public ImporterSettingFieldModel(string key, string typeJson, string? label, string? tooltip, bool hidden)
            {
                Key = key;
                TypeJson = typeJson;
                Label = label;
                Tooltip = tooltip;
                Hidden = hidden;
            }

            public string Key { get; }
            public string TypeJson { get; }
            public string? Label { get; }
            public string? Tooltip { get; }
            public bool Hidden { get; }
        }

        private static bool TryBuildImporterSettingsSchema(
            Compilation compilation,
            EditorDeclarationScan scan,
            INamedTypeSymbol importerType,
            INamedTypeSymbol importerBase,
            out string? schemaJson
        )
        {
            schemaJson = null;
            bool valid = true;

            if (!ValidateImporterClassAttributesAndInterfaces(scan, importerType, importerBase))
                valid = false;

            if (!ValidateUnserializedImporterFields(compilation, scan, importerType, importerBase))
                valid = false;

            List<IFieldSymbol> fields = GeneratorFields.Collect(importerType, compilation.Assembly, stopAt: current =>
                SymbolEqualityComparer.Default.Equals(current, importerBase)
            );

            var built = new List<ImporterSettingFieldModel>(fields.Count);
            var usedKeys = new HashSet<string>(StringComparer.Ordinal);
            var visiting = new HashSet<INamedTypeSymbol>(SymbolEqualityComparer.Default);
            foreach (IFieldSymbol field in fields)
            {
                string key = AcaciaNaming.StoredKey(field.Name);
                if (!IsValidImporterSchemaKey(key))
                {
                    ReportEditorDeclaration(
                        scan,
                        field,
                        $"Asset importer setting field '{field.Name}' maps to invalid key '{key}'; "
                            + "keys must start with an ASCII lowercase letter and contain only lowercase letters, "
                            + "digits or '_'."
                    );
                    valid = false;
                    continue;
                }

                if (key == "settings_version")
                {
                    ReportEditorDeclaration(
                        scan,
                        field,
                        $"Asset importer setting field '{field.Name}' cannot use the reserved key 'settings_version'."
                    );
                    valid = false;
                    continue;
                }

                if (!usedKeys.Add(key))
                {
                    ReportEditorDeclaration(
                        scan,
                        field,
                        $"Asset importer '{importerType.Name}' has more than one setting field stored under "
                            + $"key '{key}'."
                    );
                    valid = false;
                    continue;
                }

                if (
                    !TryReadImporterFieldAttributes(
                        scan,
                        field,
                        isTopLevel: true,
                        out NumericRange? range,
                        out string? label,
                        out string? tooltip,
                        out bool hidden
                    )
                )
                {
                    valid = false;
                    continue;
                }

                if (
                    !TryBuildImporterTypeJson(
                        compilation,
                        scan,
                        field,
                        field.Type,
                        range,
                        visiting,
                        out string typeJson
                    )
                )
                {
                    valid = false;
                    continue;
                }

                built.Add(new ImporterSettingFieldModel(key, typeJson, label, tooltip, hidden));
            }

            if (!valid)
                return false;

            if (built.Count == 0)
            {
                schemaJson = null;
                return true;
            }

            built.Sort((left, right) => string.CompareOrdinal(left.Key, right.Key));
            var sb = new StringBuilder();
            sb.Append("{\"fields\":[");
            for (int i = 0; i < built.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');
                ImporterSettingFieldModel entry = built[i];
                sb.Append("{\"key\":").Append(GeneratorStrings.JsonString(entry.Key));
                sb.Append(",\"type\":").Append(entry.TypeJson);
                if (entry.Label is not null)
                    sb.Append(",\"label\":").Append(GeneratorStrings.JsonString(entry.Label));
                if (entry.Tooltip is not null)
                    sb.Append(",\"tooltip\":").Append(GeneratorStrings.JsonString(entry.Tooltip));
                if (entry.Hidden)
                    sb.Append(",\"hidden\":true");
                sb.Append('}');
            }
            sb.Append("]}");
            schemaJson = sb.ToString();
            return true;
        }

        private static bool ValidateImporterClassAttributesAndInterfaces(
            EditorDeclarationScan scan,
            INamedTypeSymbol importerType,
            INamedTypeSymbol importerBase
        )
        {
            bool valid = true;
            if (importerType.AllInterfaces.Any(iface => GeneratorTypes.IsExactEngineType(iface, "IUpgradable")))
            {
                ReportEditorDeclaration(
                    scan,
                    importerType,
                    $"Asset importer '{importerType.Name}' cannot implement IUpgradable; importer settings "
                        + "reconcile by field name and use [AssetImporter(Version = ...)]."
                );
                valid = false;
            }

            for (
                INamedTypeSymbol? current = importerType;
                current is not null && !SymbolEqualityComparer.Default.Equals(current, importerBase);
                current = current.BaseType
            )
            {
                foreach (AttributeData attribute in current.GetAttributes())
                {
                    INamedTypeSymbol? attrClass = attribute.AttributeClass;
                    if (attrClass is null)
                        continue;
                    if (
                        SymbolEqualityComparer.Default.Equals(current, importerType)
                        && attrClass.Name == AssetImporterAttributeName
                        && attrClass.ContainingNamespace?.ToDisplayString() == EditorAssetsNamespace
                    )
                    {
                        continue;
                    }
                    if (IsAcaciaOrInspectorAttribute(attrClass))
                    {
                        ReportEditorDeclaration(
                            scan,
                            current,
                            $"Attribute '[{ShortAttributeName(attrClass)}]' is not supported on asset importer "
                                + $"'{current.Name}'."
                        );
                        valid = false;
                    }
                }
            }

            return valid;
        }

        private static bool ValidateUnserializedImporterFields(
            Compilation compilation,
            EditorDeclarationScan scan,
            INamedTypeSymbol importerType,
            INamedTypeSymbol importerBase
        )
        {
            bool valid = true;
            for (
                INamedTypeSymbol? current = importerType;
                current is not null && !SymbolEqualityComparer.Default.Equals(current, importerBase);
                current = current.BaseType
            )
            {
                if (!SymbolEqualityComparer.Default.Equals(current.ContainingAssembly, compilation.Assembly))
                    continue;
                foreach (ISymbol member in current.GetMembers())
                {
                    if (member is not IFieldSymbol field || GeneratorFields.IsSerialized(field, compilation.Assembly))
                        continue;
                    foreach (AttributeData attribute in field.GetAttributes())
                    {
                        INamedTypeSymbol? attrClass = attribute.AttributeClass;
                        if (attrClass is null || !IsAcaciaOrInspectorAttribute(attrClass))
                            continue;
                        ReportEditorDeclaration(
                            scan,
                            field,
                            $"Attribute '[{ShortAttributeName(attrClass)}]' has no effect on non-serialized field "
                                + $"'{field.Name}' of asset importer '{importerType.Name}'."
                        );
                        valid = false;
                    }
                }
            }

            return valid;
        }

        private static bool TryReadImporterFieldAttributes(
            EditorDeclarationScan scan,
            IFieldSymbol field,
            bool isTopLevel,
            out NumericRange? range,
            out string? label,
            out string? tooltip,
            out bool hidden
        )
        {
            range = null;
            label = null;
            tooltip = null;
            hidden = false;
            bool valid = true;

            foreach (AttributeData attribute in field.GetAttributes())
            {
                INamedTypeSymbol? attrClass = attribute.AttributeClass;
                if (attrClass is null)
                    continue;

                if (GeneratorTypes.IsExactEngineType(attrClass, "SerializeFieldAttribute"))
                    continue;

                if (GeneratorTypes.IsExactEngineType(attrClass, "RangeAttribute"))
                {
                    if (range.HasValue)
                    {
                        ReportEditorDeclaration(
                            scan,
                            field,
                            $"Setting field '{field.Name}' declares [Range] more than once."
                        );
                        valid = false;
                        continue;
                    }
                    if (
                        attribute.ConstructorArguments.Length != 2
                        || attribute.ConstructorArguments[0].Value is not float min
                        || attribute.ConstructorArguments[1].Value is not float max
                        || !IsFiniteFloat(min)
                        || !IsFiniteFloat(max)
                        || min > max
                    )
                    {
                        ReportEditorDeclaration(
                            scan,
                            field,
                            $"[Range] on setting field '{field.Name}' must have finite bounds with min <= max."
                        );
                        valid = false;
                        continue;
                    }
                    range = new NumericRange(min, max);
                    continue;
                }

                if (GeneratorTypes.IsExactEngineType(attrClass, "TooltipAttribute"))
                {
                    if (!isTopLevel)
                    {
                        ReportEditorDeclaration(
                            scan,
                            field,
                            $"[Tooltip] on nested setting field '{field.Name}' is only supported on top-level "
                                + "importer setting fields."
                        );
                        valid = false;
                        continue;
                    }
                    if (tooltip is not null)
                    {
                        ReportEditorDeclaration(
                            scan,
                            field,
                            $"Setting field '{field.Name}' declares [Tooltip] more than once."
                        );
                        valid = false;
                        continue;
                    }
                    string? text =
                        attribute.ConstructorArguments.Length == 1
                            ? attribute.ConstructorArguments[0].Value as string
                            : null;
                    if (string.IsNullOrWhiteSpace(text))
                    {
                        ReportEditorDeclaration(
                            scan,
                            field,
                            $"[Tooltip] on setting field '{field.Name}' must be non-empty."
                        );
                        valid = false;
                        continue;
                    }
                    tooltip = text;
                    continue;
                }

                if (GeneratorTypes.IsExactEngineType(attrClass, "InspectorNameAttribute"))
                {
                    if (!isTopLevel)
                    {
                        ReportEditorDeclaration(
                            scan,
                            field,
                            $"[InspectorName] on nested setting field '{field.Name}' is only supported on top-level "
                                + "importer setting fields."
                        );
                        valid = false;
                        continue;
                    }
                    if (label is not null)
                    {
                        ReportEditorDeclaration(
                            scan,
                            field,
                            $"Setting field '{field.Name}' declares [InspectorName] more than once."
                        );
                        valid = false;
                        continue;
                    }
                    string? displayName =
                        attribute.ConstructorArguments.Length == 1
                            ? attribute.ConstructorArguments[0].Value as string
                            : null;
                    if (string.IsNullOrWhiteSpace(displayName))
                    {
                        ReportEditorDeclaration(
                            scan,
                            field,
                            $"[InspectorName] on setting field '{field.Name}' must be non-empty."
                        );
                        valid = false;
                        continue;
                    }
                    label = displayName;
                    continue;
                }

                if (GeneratorTypes.IsExactEngineType(attrClass, "HideInInspectorAttribute"))
                {
                    if (!isTopLevel)
                    {
                        ReportEditorDeclaration(
                            scan,
                            field,
                            $"[HideInInspector] on nested setting field '{field.Name}' is only supported on top-level "
                                + "importer setting fields."
                        );
                        valid = false;
                        continue;
                    }
                    if (hidden)
                    {
                        ReportEditorDeclaration(
                            scan,
                            field,
                            $"Setting field '{field.Name}' declares [HideInInspector] more than once."
                        );
                        valid = false;
                        continue;
                    }
                    hidden = true;
                    continue;
                }

                if (IsAcaciaOrInspectorAttribute(attrClass))
                {
                    ReportEditorDeclaration(
                        scan,
                        field,
                        $"Attribute '[{ShortAttributeName(attrClass)}]' is not supported on asset importer setting "
                            + $"field '{field.Name}'."
                    );
                    valid = false;
                }
            }

            return valid;
        }

        private static bool TryBuildImporterTypeJson(
            Compilation compilation,
            EditorDeclarationScan scan,
            IFieldSymbol field,
            ITypeSymbol type,
            NumericRange? range,
            HashSet<INamedTypeSymbol> visiting,
            out string json
        )
        {
            json = string.Empty;

            if (type.SpecialType == SpecialType.System_Boolean)
            {
                if (!RejectRangeOnNonNumeric(scan, field, range))
                    return false;
                json = "{\"type\":\"boolean\"}";
                return true;
            }

            if (type.SpecialType == SpecialType.System_String)
            {
                if (!RejectRangeOnNonNumeric(scan, field, range))
                    return false;
                json = "{\"type\":\"string\"}";
                return true;
            }

            if (TryGetImporterIntegerBounds(type.SpecialType, out long? defaultMin, out long? defaultMax))
            {
                long? minimum = defaultMin;
                long? maximum = defaultMax;
                if (range.HasValue)
                {
                    double min = range.Value.Min;
                    double max = range.Value.Max;
                    if (Math.Truncate(min) != min || Math.Truncate(max) != max)
                    {
                        ReportEditorDeclaration(
                            scan,
                            field,
                            $"[Range] on integer setting field '{field.Name}' must use whole-number bounds."
                        );
                        return false;
                    }
                    double typeMin = defaultMin.HasValue ? (double)defaultMin.Value : -9223372036854775808.0;
                    bool maxTooLarge = defaultMax.HasValue
                        ? max > (double)defaultMax.Value
                        : max >= 9223372036854775808.0;
                    if (min < typeMin || maxTooLarge)
                    {
                        ReportEditorDeclaration(
                            scan,
                            field,
                            $"[Range] on integer setting field '{field.Name}' exceeds the range of "
                                + $"'{type.ToDisplayString()}'."
                        );
                        return false;
                    }
                    minimum = (long)min;
                    maximum = (long)max;
                }

                var sb = new StringBuilder("{\"type\":\"integer\"");
                if (minimum.HasValue)
                    sb.Append(",\"minimum\":").Append(minimum.Value.ToString(CultureInfo.InvariantCulture));
                if (maximum.HasValue)
                    sb.Append(",\"maximum\":").Append(maximum.Value.ToString(CultureInfo.InvariantCulture));
                sb.Append('}');
                json = sb.ToString();
                return true;
            }

            if (type.SpecialType == SpecialType.System_Single || type.SpecialType == SpecialType.System_Double)
            {
                var sb = new StringBuilder("{\"type\":\"float\"");
                if (range.HasValue)
                {
                    sb.Append(",\"minimum\":").Append(FormatJsonFloat(range.Value.Min));
                    sb.Append(",\"maximum\":").Append(FormatJsonFloat(range.Value.Max));
                }
                sb.Append('}');
                json = sb.ToString();
                return true;
            }

            if (!RejectRangeOnNonNumeric(scan, field, range))
                return false;

            if (type.TypeKind == TypeKind.Enum)
                return TryBuildImporterEnumJson(scan, field, (INamedTypeSymbol)type, out json);

            if (type is IArrayTypeSymbol array)
            {
                if (array.Rank != 1)
                {
                    ReportEditorDeclaration(
                        scan,
                        field,
                        $"Setting field '{field.Name}' uses unsupported multidimensional array "
                            + $"'{type.ToDisplayString()}'."
                    );
                    return false;
                }
                if (array.ElementType is IArrayTypeSymbol || GeneratorTypes.IsListType(array.ElementType, out _))
                {
                    ReportEditorDeclaration(
                        scan,
                        field,
                        $"Setting field '{field.Name}' cannot nest an array or list directly inside an array or list."
                    );
                    return false;
                }
                if (
                    !TryBuildImporterTypeJson(
                        compilation,
                        scan,
                        field,
                        array.ElementType,
                        null,
                        visiting,
                        out string elem
                    )
                )
                    return false;
                json = "{\"type\":\"array\",\"element\":" + elem + "}";
                return true;
            }

            if (type is not INamedTypeSymbol named)
            {
                ReportUnsupportedImporterSettingType(scan, field, type);
                return false;
            }

            if (GeneratorTypes.IsListType(named, out ITypeSymbol? listElement))
            {
                if (listElement! is IArrayTypeSymbol || GeneratorTypes.IsListType(listElement!, out _))
                {
                    ReportEditorDeclaration(
                        scan,
                        field,
                        $"Setting field '{field.Name}' cannot nest an array or list directly inside an array or list."
                    );
                    return false;
                }
                if (!TryBuildImporterTypeJson(compilation, scan, field, listElement!, null, visiting, out string elem))
                    return false;
                json = "{\"type\":\"array\",\"element\":" + elem + "}";
                return true;
            }

            if (GeneratorTypes.IsDictionaryType(named, out ITypeSymbol? keyType, out ITypeSymbol? valueType))
            {
                if (keyType!.SpecialType != SpecialType.System_String)
                {
                    ReportEditorDeclaration(
                        scan,
                        field,
                        $"Setting field '{field.Name}' uses dictionary key '{keyType.ToDisplayString()}'; "
                            + "importer setting maps must use string keys."
                    );
                    return false;
                }
                if (!TryBuildImporterTypeJson(compilation, scan, field, valueType!, null, visiting, out string valJson))
                    return false;
                json = "{\"type\":\"map\",\"value\":" + valJson + "}";
                return true;
            }

            if (
                named.OriginalDefinition.SpecialType == SpecialType.System_Nullable_T
                || GeneratorTypes.IsHashSetType(named, out _)
                || named.SpecialType == SpecialType.System_Object
                || (named.TypeKind != TypeKind.Class && named.TypeKind != TypeKind.Struct)
                || IsBuiltInNonSchemaStructOrClass(named)
            )
            {
                ReportUnsupportedImporterSettingType(scan, field, type);
                return false;
            }

            return TryBuildImporterObjectJson(compilation, scan, field, named, visiting, out json);
        }

        private static bool TryBuildImporterEnumJson(
            EditorDeclarationScan scan,
            IFieldSymbol field,
            INamedTypeSymbol enumType,
            out string json
        )
        {
            json = string.Empty;
            if (GeneratorTypes.HasAttribute(enumType, attr => GeneratorTypes.IsExactSystemType(attr, "FlagsAttribute")))
            {
                ReportEditorDeclaration(
                    scan,
                    field,
                    $"Setting field '{field.Name}' uses [Flags] enum '{enumType.ToDisplayString()}', "
                        + "which cannot be represented as a single importer setting choice."
                );
                return false;
            }

            List<IFieldSymbol> members = enumType
                .GetMembers()
                .OfType<IFieldSymbol>()
                .Where(member => member.IsConst)
                .ToList();
            if (members.Count == 0)
            {
                ReportEditorDeclaration(
                    scan,
                    field,
                    $"Setting field '{field.Name}' uses empty enum '{enumType.ToDisplayString()}', "
                        + "which has no choices."
                );
                return false;
            }

            foreach (IFieldSymbol member in members)
            {
                if (GeneratorTypes.FormerNames(member).Length > 0)
                {
                    ReportEditorDeclaration(
                        scan,
                        field,
                        $"Enum '{enumType.ToDisplayString()}' member '{member.Name}' used by setting field "
                            + $"'{field.Name}' cannot carry [FormerlyNamed]."
                    );
                    return false;
                }
            }

            string values = GeneratorStrings.JsonStringArray(members.Select(m => m.Name));
            json = "{\"type\":\"choice\",\"values\":" + values + "}";
            return true;
        }

        private static bool TryBuildImporterObjectJson(
            Compilation compilation,
            EditorDeclarationScan scan,
            IFieldSymbol rootField,
            INamedTypeSymbol objectType,
            HashSet<INamedTypeSymbol> visiting,
            out string json
        )
        {
            json = string.Empty;

            if (
                objectType.IsAbstract
                || objectType.IsStatic
                || objectType.IsRefLikeType
                || objectType.IsFileLocal
                || IsInGenericType(objectType)
                || !compilation.IsSymbolAccessibleWithin(objectType, compilation.Assembly)
                || !GeneratorTypes.HasSerializableAttribute(objectType)
                || !HasAccessibleParameterlessConstructor(objectType, compilation)
                || GeneratorTypes.InheritsFrom(objectType, "AcaciaDataAsset")
                || GeneratorTypes.InheritsFrom(objectType, "Component")
                || TreeCodecGenerator.IsWindow(objectType)
                || TreeCodecGenerator.IsImporter(objectType)
            )
            {
                ReportUnsupportedImporterSettingType(scan, rootField, objectType);
                return false;
            }

            if (
                GeneratorTypes.VersionOf(objectType) != GeneratorTypes.DefaultTreeVersion
                || GeneratorTypes.FormerNames(objectType).Length > 0
                || objectType.AllInterfaces.Any(iface => GeneratorTypes.IsExactEngineType(iface, "IUpgradable"))
            )
            {
                ReportEditorDeclaration(
                    scan,
                    rootField,
                    $"Setting type '{objectType.ToDisplayString()}' used by field '{rootField.Name}' cannot use "
                        + "[Version], [FormerlyNamed] or IUpgradable."
                );
                return false;
            }

            if (!visiting.Add(objectType))
            {
                ReportEditorDeclaration(
                    scan,
                    rootField,
                    $"Setting field '{rootField.Name}' uses cyclic type '{objectType.ToDisplayString()}'."
                );
                return false;
            }

            try
            {
                List<IFieldSymbol> nestedFields = GeneratorFields.Collect(objectType, compilation.Assembly);
                var usedKeys = new HashSet<string>(StringComparer.Ordinal);
                var entries = new List<KeyValuePair<string, string>>(nestedFields.Count);
                bool valid = true;

                foreach (IFieldSymbol nested in nestedFields)
                {
                    string key = AcaciaNaming.StoredKey(nested.Name);
                    if (!IsValidImporterSchemaKey(key))
                    {
                        ReportEditorDeclaration(
                            scan,
                            nested,
                            $"Nested importer setting field '{objectType.Name}.{nested.Name}' maps to invalid key "
                                + $"'{key}'."
                        );
                        valid = false;
                        continue;
                    }
                    if (!usedKeys.Add(key))
                    {
                        ReportEditorDeclaration(
                            scan,
                            nested,
                            $"Nested importer setting type '{objectType.Name}' has more than one field stored under "
                                + $"key '{key}'."
                        );
                        valid = false;
                        continue;
                    }
                    if (
                        !TryReadImporterFieldAttributes(
                            scan,
                            nested,
                            isTopLevel: false,
                            out NumericRange? nestedRange,
                            out _,
                            out _,
                            out _
                        )
                    )
                    {
                        valid = false;
                        continue;
                    }
                    if (
                        !TryBuildImporterTypeJson(
                            compilation,
                            scan,
                            nested,
                            nested.Type,
                            nestedRange,
                            visiting,
                            out string nestedJson
                        )
                    )
                    {
                        valid = false;
                        continue;
                    }
                    entries.Add(new KeyValuePair<string, string>(key, nestedJson));
                }

                if (!valid)
                    return false;

                entries.Sort((left, right) => string.CompareOrdinal(left.Key, right.Key));
                var sb = new StringBuilder("{\"type\":\"object\",\"fields\":{");
                for (int i = 0; i < entries.Count; i++)
                {
                    if (i > 0)
                        sb.Append(',');
                    sb.Append(GeneratorStrings.JsonString(entries[i].Key)).Append(':').Append(entries[i].Value);
                }
                sb.Append("}}");
                json = sb.ToString();
                return true;
            }
            finally
            {
                visiting.Remove(objectType);
            }
        }

        private static bool TryGetImporterIntegerBounds(SpecialType specialType, out long? minimum, out long? maximum)
        {
            switch (specialType)
            {
                case SpecialType.System_SByte:
                    minimum = sbyte.MinValue;
                    maximum = sbyte.MaxValue;
                    return true;
                case SpecialType.System_Byte:
                    minimum = byte.MinValue;
                    maximum = byte.MaxValue;
                    return true;
                case SpecialType.System_Int16:
                    minimum = short.MinValue;
                    maximum = short.MaxValue;
                    return true;
                case SpecialType.System_UInt16:
                    minimum = ushort.MinValue;
                    maximum = ushort.MaxValue;
                    return true;
                case SpecialType.System_Int32:
                    minimum = int.MinValue;
                    maximum = int.MaxValue;
                    return true;
                case SpecialType.System_UInt32:
                    minimum = uint.MinValue;
                    maximum = uint.MaxValue;
                    return true;
                case SpecialType.System_Int64:
                    minimum = null;
                    maximum = null;
                    return true;
                default:
                    minimum = null;
                    maximum = null;
                    return false;
            }
        }

        private static bool HasAccessibleParameterlessConstructor(INamedTypeSymbol type, Compilation compilation)
        {
            if (!type.IsValueType)
                return GeneratorTypes.HasCallableParameterlessConstructor(type, compilation);
            foreach (IMethodSymbol constructor in type.InstanceConstructors)
            {
                if (
                    constructor.Parameters.Length == 0
                    && !constructor.IsImplicitlyDeclared
                    && !compilation.IsSymbolAccessibleWithin(constructor, compilation.Assembly)
                )
                {
                    return false;
                }
            }
            return true;
        }

        private static bool IsBuiltInNonSchemaStructOrClass(INamedTypeSymbol type)
        {
            if (GeneratorTypes.IsFrameworkAssembly(type.ContainingAssembly))
                return true;
            string? assembly = type.ContainingAssembly?.Name;
            return assembly == "Acacia.Engine" || assembly == "Acacia.Editor";
        }

        private static bool RejectRangeOnNonNumeric(EditorDeclarationScan scan, IFieldSymbol field, NumericRange? range)
        {
            if (!range.HasValue)
                return true;
            ReportEditorDeclaration(
                scan,
                field,
                $"[Range] on setting field '{field.Name}' is only supported on numeric fields."
            );
            return false;
        }

        private static void ReportUnsupportedImporterSettingType(
            EditorDeclarationScan scan,
            IFieldSymbol field,
            ITypeSymbol type
        )
        {
            ReportEditorDeclaration(
                scan,
                field,
                $"Asset importer setting field '{field.Name}' has unsupported type '{type.ToDisplayString()}'."
            );
        }

        private static bool IsAcaciaOrInspectorAttribute(INamedTypeSymbol attributeClass)
        {
            string ns = attributeClass.ContainingNamespace?.ToDisplayString() ?? string.Empty;
            if (ns == "Acacia" || ns.StartsWith("Acacia.", StringComparison.Ordinal))
                return true;
            return GeneratorTypes.InheritsFrom(attributeClass, "InspectorAttribute");
        }

        private static string ShortAttributeName(INamedTypeSymbol attributeClass) =>
            attributeClass.Name.EndsWith("Attribute", StringComparison.Ordinal)
                ? attributeClass.Name.Substring(0, attributeClass.Name.Length - "Attribute".Length)
                : attributeClass.Name;

        private static bool IsValidImporterSchemaKey(string key)
        {
            if (key.Length == 0)
                return false;
            char first = key[0];
            if (first < 'a' || first > 'z')
                return false;
            for (int i = 1; i < key.Length; i++)
            {
                char ch = key[i];
                bool ok = (ch >= 'a' && ch <= 'z') || (ch >= '0' && ch <= '9') || ch == '_';
                if (!ok)
                    return false;
            }
            return true;
        }

        private static bool IsFiniteFloat(float value) => !float.IsNaN(value) && !float.IsInfinity(value);

        private static string FormatJsonFloat(double value)
        {
            if (value == 0.0)
                return "0.0";
            string text = value.ToString("R", CultureInfo.InvariantCulture);
            if (text.IndexOf('.') < 0 && text.IndexOf('E') < 0 && text.IndexOf('e') < 0)
                text += ".0";
            return text;
        }
    }
}
