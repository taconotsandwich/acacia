using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Operations;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private sealed partial class ReferenceModelBuilder
        {
            private ITypeSymbol SubstituteGenericType(
                ITypeSymbol type,
                IReadOnlyDictionary<ITypeParameterSymbol, ITypeSymbol> substitutions
            )
            {
                if (
                    type is ITypeParameterSymbol parameter
                    && substitutions.TryGetValue(parameter, out ITypeSymbol? replacement)
                )
                {
                    return replacement;
                }
                if (type is IArrayTypeSymbol array)
                {
                    return _compilation.CreateArrayTypeSymbol(
                        SubstituteGenericType(array.ElementType, substitutions),
                        array.Rank
                    );
                }
                if (type is INamedTypeSymbol named && named.IsGenericType)
                {
                    ITypeSymbol[] arguments = named
                        .TypeArguments.Select(argument => SubstituteGenericType(argument, substitutions))
                        .ToArray();
                    return named.ConstructedFrom.Construct(arguments);
                }
                return type;
            }

            private bool IsSupportedReferenceStorage(
                IFieldSymbol field,
                ReferenceContractInfo contract,
                out string? error
            )
            {
                if (IsDirectReferenceFieldType(field.Type))
                {
                    error = null;
                    return true;
                }

                string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string fullTypeName = field.Type.ClrName();
                SerializableFieldInfo? info = ClassifySerializableField(
                    _compilation.Assembly,
                    field.Name,
                    codeTypeName,
                    fullTypeName,
                    field.Type,
                    referenceContract: contract,
                    referenceBuilder: this
                );
                if (info != null && IsNativeBackedDynamicField(info))
                {
                    error = null;
                    return true;
                }

                if (GeneratorTypes.IsDictionaryType(field.Type, out ITypeSymbol? keyType, out _))
                {
                    error =
                        $"dictionary key type '{keyType!.ClrName()}' must be a supported "
                        + "scalar, enum, string, or reference-free valid [Serializable] struct layout";
                    return false;
                }

                error = $"field type '{fullTypeName}' cannot be represented by RID storage";
                return false;
            }

            private void BuildQueuedTypes()
            {
                if (_isBuilding)
                    return;
                _isBuilding = true;
                try
                {
                    while (true)
                    {
                        INamedTypeSymbol? symbol = _queuedTypes
                            .Keys.Where(candidate => !_builtTypes.ContainsKey(candidate.CanonicalName()))
                            .OrderBy(type => type.CanonicalName(), StringComparer.Ordinal)
                            .FirstOrDefault();
                        if (symbol == null)
                            break;

                        string fullName = symbol.CanonicalName();
                        List<FixedNativeFieldInfo> fixedFields = CollectFixedNativeFields(symbol, _compilation, this);
                        List<SerializableFieldInfo> dynamicFields = CollectDynamicFields(
                            symbol,
                            _compilation,
                            this,
                            baseFirst: true
                        );
                        List<AggregateFieldInfo> aggregateFields = CollectAggregateFields(
                            symbol,
                            _compilation,
                            this,
                            baseFirst: true
                        );
                        ValidateReferenceTypeLayout(symbol);
                        _builtTypes.Add(
                            fullName,
                            new ReferenceTypeInfo(
                                fullName,
                                symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                                GeneratorTypes.TypeId(fullName),
                                fixedFields,
                                dynamicFields,
                                aggregateFields,
                                SymbolLocation(symbol),
                                IsForeign(symbol) ? symbol.OriginalDefinition.ContainingAssembly.Name : null,
                                IsForeign(symbol) ? ForeignStoredFields(symbol) : null
                            )
                        );
                    }
                }
                finally
                {
                    _isBuilding = false;
                }
            }

            private void ValidateReferenceTypeLayout(INamedTypeSymbol symbol)
            {
                IAssemblySymbol consumer = _compilation.Assembly;
                var seenNames = new HashSet<string>(StringComparer.Ordinal);
                INamedTypeSymbol? current = symbol;
                while (current != null && current.SpecialType != SpecialType.System_Object)
                {
                    bool isDerived = !SymbolEqualityComparer.Default.Equals(current, symbol);
                    foreach (IFieldSymbol field in current.GetMembers().OfType<IFieldSymbol>())
                    {
                        if (field.IsStatic || field.IsConst)
                            continue;

                        bool isSerialized = GeneratorFields.IsSerialized(field, consumer);
                        if (!seenNames.Add(field.Name))
                        {
                            if (isSerialized)
                            {
                                ReportUnsupportedLayout(
                                    symbol,
                                    field,
                                    $"serialized inherited field '{field.ContainingType.ClrName()}.{field.Name}' "
                                        + "is hidden by a more-derived field with the same name; the RID mini-layout "
                                        + "cannot round-trip both values"
                                );
                            }
                            continue;
                        }
                        if (!isSerialized)
                            continue;

                        if (
                            isDerived
                            && field.DeclaredAccessibility != Accessibility.Public
                            && !IsInheritedFieldAccessible(field)
                        )
                        {
                            ReportUnsupportedLayout(
                                symbol,
                                field,
                                $"serialized inherited field '{field.ContainingType.ClrName()}.{field.Name}' "
                                    + "is inaccessible to the generated reference accessor and would be lost"
                            );
                            continue;
                        }

                        ReferenceContractInfo? referenceContract = AnalyzeField(field);
                        if (HasReferenceAttribute(field) && referenceContract == null)
                            continue;

                        if (
                            referenceContract == null
                            && field.Type is INamedTypeSymbol aggregateType
                            && IsSerializableAggregateType(field.Type)
                        )
                        {
                            if (
                                !TryAnalyzeAggregateType(
                                    consumer,
                                    aggregateType,
                                    collectionRole: false,
                                    field.Name,
                                    out _,
                                    out string aggregateError,
                                    this
                                )
                            )
                            {
                                ReportUnsupportedLayout(symbol, field, aggregateError);
                            }
                            continue;
                        }

                        if (
                            IsFixedNativeField(field)
                            || (referenceContract != null && IsDirectReferenceFieldType(field.Type))
                        )
                        {
                            continue;
                        }

                        string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                        string fullTypeName = field.Type.ClrName();
                        SerializableFieldInfo? info = ClassifySerializableField(
                            consumer,
                            field.Name,
                            codeTypeName,
                            fullTypeName,
                            field.Type,
                            referenceContract: referenceContract,
                            referenceBuilder: this
                        );
                        if (info == null || !IsNativeBackedDynamicField(info))
                        {
                            ReportUnsupportedLayout(
                                symbol,
                                field,
                                $"field type '{fullTypeName}' cannot be represented in the RID mini-layout"
                            );
                        }
                    }
                    current = current.BaseType;
                }
            }

            private void ReportUnsupportedLayout(INamedTypeSymbol implementation, IFieldSymbol field, string detail)
            {
                string owner = implementation.ClrName() + "." + field.Name;
                string key = "layout\u001f" + owner + "\u001f" + detail;
                if (!_reported.Add(key))
                    return;
                Violations.Add(
                    new ReferenceViolation(
                        ReferenceViolationKind.UnsupportedContract,
                        owner,
                        $"reference implementation layout is invalid: {detail}",
                        SymbolLocation(field)
                    )
                );
            }

            private bool TryGetReferenceRole(IFieldSymbol field, out ITypeSymbol? roleType, out string? error)
            {
                if (field.Type is IArrayTypeSymbol array)
                {
                    if (array.Rank != 1)
                    {
                        roleType = null;
                        error = "only one-dimensional reference arrays are supported";
                        return false;
                    }
                    roleType = array.ElementType;
                    error = null;
                    return true;
                }
                if (
                    GeneratorTypes.IsListType(field.Type, out ITypeSymbol? listElement)
                    || GeneratorTypes.IsHashSetType(field.Type, out listElement)
                )
                {
                    roleType = listElement;
                    error = null;
                    return true;
                }
                if (GeneratorTypes.IsDictionaryType(field.Type, out ITypeSymbol? keyType, out ITypeSymbol? valueType))
                {
                    if (
                        keyType != null
                        && keyType.SpecialType != SpecialType.System_String
                        && IsDirectReferenceType(keyType)
                    )
                    {
                        roleType = null;
                        error =
                            $"Dictionary reference keys are forbidden; key type '{keyType.ClrName()}' would require "
                            + "RID identity";
                        return false;
                    }
                    if (
                        keyType is INamedTypeSymbol namedKey
                        && TryFindReferenceLeaf(
                            _compilation.Assembly,
                            namedKey,
                            new HashSet<INamedTypeSymbol>(SymbolEqualityComparer.Default),
                            out string? referencePath
                        )
                    )
                    {
                        roleType = null;
                        error =
                            $"Dictionary reference keys are forbidden; key layout '{keyType.ClrName()}.{referencePath}"
                            + "' contains RID identity";
                        return false;
                    }
                    roleType = valueType;
                    error = null;
                    return valueType != null;
                }
                roleType = field.Type;
                error = null;
                return true;
            }

            private void ValidateInitializer(IFieldSymbol field)
            {
                if (
                    !TryGetFieldInitializerOperation(field, _compilation, out IOperation? operation)
                    || operation == null
                )
                {
                    return;
                }
                IOperation value = UnwrapDefaultOperation(operation);
                if (
                    value is IDefaultValueOperation
                    || (value.ConstantValue.HasValue && value.ConstantValue.Value == null)
                )
                {
                    return;
                }

                string key = "initializer\u001f" + FieldKey(field);
                if (!_reported.Add(key))
                    return;
                Violations.Add(
                    new ReferenceViolation(
                        ReferenceViolationKind.InvalidInitializer,
                        field.Name,
                        string.Empty,
                        GetFieldInitializerLocation(field) ?? SymbolLocation(field)
                    )
                );
            }

            private void ReportStruct(string contract, string implementation, Location location)
            {
                string key = "struct\u001f" + contract + "\u001f" + implementation;
                if (!_reported.Add(key))
                    return;
                Violations.Add(
                    new ReferenceViolation(
                        ReferenceViolationKind.StructImplementation,
                        contract,
                        string.Empty,
                        location,
                        implementation
                    )
                );
            }

            private void ReportUnsupported(IFieldSymbol field, string detail, Location? location = null)
            {
                string key = "unsupported\u001f" + FieldKey(field) + "\u001f" + detail;
                if (!_reported.Add(key))
                    return;
                Violations.Add(
                    new ReferenceViolation(
                        ReferenceViolationKind.UnsupportedContract,
                        field.Name,
                        detail,
                        location ?? ReferenceAttributeLocation(field)
                    )
                );
            }

            private static string FieldKey(IFieldSymbol field) => field.ContainingType.ClrName() + "." + field.Name;

            private static bool TryFindReferenceLeaf(
                IAssemblySymbol consumer,
                INamedTypeSymbol type,
                HashSet<INamedTypeSymbol> active,
                out string? path
            )
            {
                if (!active.Add(type))
                {
                    path = null;
                    return false;
                }

                foreach (IFieldSymbol field in GetSerializableAggregateFields(consumer, type))
                {
                    if (HasReferenceAttribute(field))
                    {
                        path = field.Name;
                        active.Remove(type);
                        return true;
                    }
                    if (
                        field.Type is INamedTypeSymbol nested
                        && IsSerializableAggregateType(field.Type)
                        && TryFindReferenceLeaf(consumer, nested, active, out string? nestedPath)
                    )
                    {
                        path = field.Name + "." + nestedPath;
                        active.Remove(type);
                        return true;
                    }
                }

                active.Remove(type);
                path = null;
                return false;
            }
        }
    }
}
