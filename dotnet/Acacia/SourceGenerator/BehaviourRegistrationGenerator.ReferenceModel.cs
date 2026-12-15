using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private sealed partial class ReferenceModelBuilder
        {
            private readonly Compilation _compilation;
            private readonly Dictionary<IFieldSymbol, ReferenceContractInfo?> _contracts = new Dictionary<
                IFieldSymbol,
                ReferenceContractInfo?
            >(SymbolEqualityComparer.Default);
            private readonly Dictionary<INamedTypeSymbol, INamedTypeSymbol> _queuedTypes = new Dictionary<
                INamedTypeSymbol,
                INamedTypeSymbol
            >(SymbolEqualityComparer.Default);
            private readonly Dictionary<string, ReferenceTypeInfo> _builtTypes = new Dictionary<
                string,
                ReferenceTypeInfo
            >(StringComparer.Ordinal);
            private readonly HashSet<string> _reported = new HashSet<string>(StringComparer.Ordinal);
            private readonly Dictionary<IFieldSymbol, string> _unclosed = new Dictionary<IFieldSymbol, string>(
                SymbolEqualityComparer.Default
            );
            private bool _isBuilding;

            public List<ReferenceViolation> Violations { get; } = new List<ReferenceViolation>();

            public ReferenceModelBuilder(Compilation compilation)
            {
                _compilation = compilation;
            }

            /// <summary>The compilation the generated code is emitted into.</summary>
            public Compilation Compilation => _compilation;

            public IReadOnlyList<ReferenceTypeInfo> ReferenceTypes
            {
                get
                {
                    BuildQueuedTypes();
                    return _builtTypes
                        .Values.OrderBy(type => type.FullyQualifiedName, StringComparer.Ordinal)
                        .ToArray();
                }
            }

            public ReferenceContractInfo? AnalyzeField(IFieldSymbol field)
            {
                if (!HasReferenceAttribute(field))
                    return null;
                if (_contracts.TryGetValue(field, out ReferenceContractInfo? cached))
                    return cached;

                _contracts.Add(field, null);
                ValidateInitializer(field);
                if (!TryGetReferenceRole(field, out ITypeSymbol? roleType, out string? shapeError))
                {
                    ReportUnsupported(field, shapeError ?? "the field shape is not supported");
                    return null;
                }

                string declaredType = roleType!.CanonicalName();
                if (roleType!.TypeKind == TypeKind.Struct)
                {
                    ReportStruct(declaredType, declaredType, SymbolLocation(roleType));
                    return null;
                }
                if (!IsDirectReferenceType(roleType))
                {
                    ReportUnsupported(field, $"declared reference role '{declaredType}' must be a class or interface");
                    return null;
                }
                if (ContainsOpenType(roleType))
                {
                    ReportUnsupported(
                        field,
                        $"declared reference role '{declaredType}' contains open or unbound generic arguments"
                    );
                    return null;
                }

                var implementers = new List<ReferenceImplementerInfo>();
                var consideredImplementers = new HashSet<string>(StringComparer.Ordinal);
                if (
                    roleType is INamedTypeSymbol declaredImplementation
                    && declaredImplementation.TypeKind == TypeKind.Class
                    && !declaredImplementation.IsAbstract
                    && !declaredImplementation.IsStatic
                )
                {
                    TryAddImplementer(
                        field,
                        declaredType,
                        declaredImplementation,
                        implementers,
                        consideredImplementers
                    );
                }
                foreach (
                    INamedTypeSymbol candidate in EnumerateCompilationTypes(_compilation.Assembly.GlobalNamespace)
                        .Concat(ForeignImplementationCandidates(roleType))
                        .OrderBy(type => type.CanonicalName(), StringComparer.Ordinal)
                )
                {
                    foreach (
                        INamedTypeSymbol constructed in ConstructImplementers(field, declaredType, candidate, roleType)
                    )
                    {
                        TryAddImplementer(field, declaredType, constructed, implementers, consideredImplementers);
                    }
                }

                ReferenceContractInfo contract = new ReferenceContractInfo(
                    declaredType,
                    implementers
                        .OrderBy(implementer => implementer.FullyQualifiedName, StringComparer.Ordinal)
                        .ToArray()
                );
                if (!IsSupportedReferenceStorage(field, contract, out string? storageError))
                {
                    ReportUnsupported(field, storageError ?? "the field shape cannot be represented by RID storage");
                    return null;
                }
                _contracts[field] = contract;
                return contract;
            }

            private void TryAddImplementer(
                IFieldSymbol field,
                string declaredType,
                INamedTypeSymbol candidate,
                List<ReferenceImplementerInfo> implementers,
                HashSet<string> consideredImplementers
            )
            {
                string candidateName = candidate.CanonicalName();
                if (HasNameConflict(field, candidate, candidateName, implementers))
                    return;
                if (!consideredImplementers.Add(candidateName))
                    return;
                if (candidate.TypeKind == TypeKind.Struct)
                {
                    ReportStruct(declaredType, candidateName, SymbolLocation(candidate));
                    return;
                }
                if (candidate.TypeKind != TypeKind.Class || candidate.IsAbstract || candidate.IsStatic)
                    return;
                if (GeneratorTypes.InheritsFrom(candidate, "Component"))
                {
                    ReportUnsupported(
                        field,
                        $"component implementation '{candidateName}' cannot use [Reference] object identity",
                        SourceLocation(candidate)
                    );
                    return;
                }
                if (ContainsOpenType(candidate))
                {
                    ReportUnsupported(
                        field,
                        $"generic implementation '{candidateName}' contains open or unbound type arguments",
                        SourceLocation(candidate)
                    );
                    return;
                }
                if (!GeneratorTypes.HasSerializableAttribute(candidate))
                {
                    ReportUnsupported(
                        field,
                        $"concrete implementation '{candidateName}' must be [Serializable]",
                        SourceLocation(candidate)
                    );
                    return;
                }

                if (!GeneratorTypes.HasCallableParameterlessConstructor(candidate, _compilation))
                {
                    ReportUnsupported(
                        field,
                        $"concrete implementation '{candidateName}' needs an accessible parameterless constructor for "
                            + "generated factories",
                        SourceLocation(candidate)
                    );
                    return;
                }

                if (HasUnstorableForeignField(field, candidate, candidateName))
                    return;

                implementers.Add(new ReferenceImplementerInfo(candidateName, GeneratorTypes.TypeId(candidateName)));
                _queuedTypes[candidate] = candidate;
                _implementerNames[candidateName] = candidate;
            }

            private IEnumerable<INamedTypeSymbol> ConstructImplementers(
                IFieldSymbol field,
                string declaredType,
                INamedTypeSymbol candidate,
                ITypeSymbol contract
            )
            {
                if (!ContainsOpenType(candidate))
                {
                    if (IsAssignableTo(candidate, contract))
                        yield return candidate;
                    yield break;
                }
                if (!candidate.IsGenericType || candidate.IsUnboundGenericType)
                {
                    yield break;
                }

                INamedTypeSymbol definition = candidate.OriginalDefinition;
                foreach (INamedTypeSymbol pattern in AssignableTypePatterns(definition))
                {
                    var substitutions = new Dictionary<ITypeParameterSymbol, ITypeSymbol>(
                        SymbolEqualityComparer.Default
                    );
                    if (!TryUnifyConstructedType(pattern, contract, substitutions))
                        continue;

                    INamedTypeSymbol[] definitionChain = GenericDefinitionChain(definition);
                    ITypeParameterSymbol[] parameters = definitionChain
                        .SelectMany(type => type.TypeParameters)
                        .ToArray();
                    var arguments = new ITypeSymbol[parameters.Length];
                    bool complete = true;
                    for (int index = 0; index < arguments.Length; index++)
                    {
                        if (
                            !substitutions.TryGetValue(parameters[index], out ITypeSymbol? argument)
                            || ContainsOpenType(argument)
                        )
                        {
                            complete = false;
                            break;
                        }
                        arguments[index] = argument;
                    }
                    if (!complete)
                    {
                        ReportUnclosed(
                            field,
                            $"generic implementation '{definition.ClrName()}' for '{declaredType}' has type parameters "
                                + "that cannot be inferred from the closed contract",
                            SymbolLocation(definition)
                        );
                        yield break;
                    }
                    if (!SatisfiesNestedGenericConstraints(definitionChain, substitutions))
                    {
                        ReportUnclosed(
                            field,
                            $"generic implementation '{definition.ClrName()}' cannot be constructed for closed "
                                + $"contract '{declaredType}' because its generic constraints are not satisfied",
                            SymbolLocation(definition)
                        );
                        yield break;
                    }

                    INamedTypeSymbol constructed = ConstructNestedGenericType(definitionChain, substitutions);
                    if (IsAssignableTo(constructed, contract))
                        yield return constructed;
                    yield break;
                }
            }

            /// <summary>
            /// Reports a generic implementation of <paramref name="field"/>'s base that cannot be
            /// closed from it, and keeps the first reason per field for the tree codecs.
            /// </summary>
            private void ReportUnclosed(IFieldSymbol field, string detail, Location location)
            {
                ReportUnsupported(field, detail, location);
                if (!_unclosed.ContainsKey(field))
                    _unclosed.Add(field, detail);
            }

            private static INamedTypeSymbol[] GenericDefinitionChain(INamedTypeSymbol definition)
            {
                var chain = new Stack<INamedTypeSymbol>();
                for (INamedTypeSymbol? current = definition; current != null; current = current.ContainingType)
                {
                    chain.Push(current.OriginalDefinition);
                }
                return chain.ToArray();
            }

            private bool SatisfiesNestedGenericConstraints(
                IReadOnlyList<INamedTypeSymbol> definitionChain,
                IReadOnlyDictionary<ITypeParameterSymbol, ITypeSymbol> substitutions
            )
            {
                foreach (INamedTypeSymbol definition in definitionChain)
                {
                    ITypeSymbol[] arguments = definition
                        .TypeParameters.Select(parameter => substitutions[parameter])
                        .ToArray();
                    if (!SatisfiesGenericConstraints(definition, arguments, substitutions))
                    {
                        return false;
                    }
                }
                return true;
            }

            private static INamedTypeSymbol ConstructNestedGenericType(
                IReadOnlyList<INamedTypeSymbol> definitionChain,
                IReadOnlyDictionary<ITypeParameterSymbol, ITypeSymbol> substitutions
            )
            {
                INamedTypeSymbol? constructed = null;
                foreach (INamedTypeSymbol definition in definitionChain)
                {
                    INamedTypeSymbol segment = constructed is null
                        ? definition
                        : constructed
                            .GetTypeMembers(definition.Name)
                            .Single(candidate => candidate.Arity == definition.Arity);
                    ITypeSymbol[] arguments = definition
                        .TypeParameters.Select(parameter => substitutions[parameter])
                        .ToArray();
                    constructed = arguments.Length == 0 ? segment : segment.Construct(arguments);
                }
                return constructed!;
            }

            private static IEnumerable<INamedTypeSymbol> AssignableTypePatterns(INamedTypeSymbol candidate)
            {
                yield return candidate;
                foreach (INamedTypeSymbol implemented in candidate.AllInterfaces)
                    yield return implemented;
                INamedTypeSymbol? current = candidate.BaseType;
                while (current != null)
                {
                    yield return current;
                    current = current.BaseType;
                }
            }

            private static bool TryUnifyConstructedType(
                ITypeSymbol pattern,
                ITypeSymbol target,
                Dictionary<ITypeParameterSymbol, ITypeSymbol> substitutions
            )
            {
                if (pattern is ITypeParameterSymbol parameter)
                {
                    if (substitutions.TryGetValue(parameter, out ITypeSymbol? existing))
                        return SymbolEqualityComparer.Default.Equals(existing, target);
                    substitutions.Add(parameter, target);
                    return true;
                }
                if (pattern is IArrayTypeSymbol patternArray && target is IArrayTypeSymbol targetArray)
                {
                    return patternArray.Rank == targetArray.Rank
                        && TryUnifyConstructedType(patternArray.ElementType, targetArray.ElementType, substitutions);
                }
                if (
                    pattern is not INamedTypeSymbol patternNamed
                    || target is not INamedTypeSymbol targetNamed
                    || !SymbolEqualityComparer.Default.Equals(
                        patternNamed.OriginalDefinition,
                        targetNamed.OriginalDefinition
                    )
                    || patternNamed.TypeArguments.Length != targetNamed.TypeArguments.Length
                )
                {
                    return SymbolEqualityComparer.Default.Equals(pattern, target);
                }
                for (int index = 0; index < patternNamed.TypeArguments.Length; index++)
                {
                    if (
                        !TryUnifyConstructedType(
                            patternNamed.TypeArguments[index],
                            targetNamed.TypeArguments[index],
                            substitutions
                        )
                    )
                    {
                        return false;
                    }
                }
                return true;
            }

            private bool SatisfiesGenericConstraints(
                INamedTypeSymbol definition,
                IReadOnlyList<ITypeSymbol> arguments,
                IReadOnlyDictionary<ITypeParameterSymbol, ITypeSymbol> substitutions
            )
            {
                for (int index = 0; index < definition.TypeParameters.Length; index++)
                {
                    ITypeParameterSymbol parameter = definition.TypeParameters[index];
                    ITypeSymbol argument = arguments[index];
                    if (parameter.HasReferenceTypeConstraint && !argument.IsReferenceType)
                        return false;
                    if (
                        (parameter.HasValueTypeConstraint || parameter.HasUnmanagedTypeConstraint)
                        && !argument.IsValueType
                    )
                    {
                        return false;
                    }
                    if (parameter.HasUnmanagedTypeConstraint && !argument.IsUnmanagedType)
                        return false;
                    if (
                        parameter.HasConstructorConstraint
                        && !argument.IsValueType
                        && (
                            argument is not INamedTypeSymbol named
                            || !named.InstanceConstructors.Any(constructor =>
                                constructor.Parameters.Length == 0
                                && constructor.DeclaredAccessibility == Accessibility.Public
                            )
                        )
                    )
                    {
                        return false;
                    }
                    foreach (ITypeSymbol constraint in parameter.ConstraintTypes)
                    {
                        ITypeSymbol substituted = SubstituteGenericType(constraint, substitutions);
                        if (!_compilation.ClassifyConversion(argument, substituted).IsImplicit)
                            return false;
                    }
                }
                return true;
            }
        }
    }
}
