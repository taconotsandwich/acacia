using Mono.Cecil;
using Mono.Cecil.Cil;
using Acacia.Weaver.ShippedMetadata;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    public bool Apply(WeaveContext context)
    {
        ModuleDefinition module = context.Module;

        string? manifestJson = ReadManifestJson(module);
        if (manifestJson is null)
        {
            // No generated ECS field manifest: the assembly carries no script with
            // fixed fields (or was never processed by the source generator). There
            // is nothing to weave.
            return false;
        }

        IReadOnlyList<CanonicalTypeMetadata> inheritableBases = ReadInheritableBases(module);

        CanonicalAssemblyMetadata manifest = ShippedMetadataCanonicalizer.Parse(
            manifestJson,
            module.Assembly.Name.FullName,
            enforceShippedContracts: false);
        ValidateManifestTypesAgainstModule(module, manifest, inheritableBases);
        IReadOnlyList<CanonicalTypeMetadata> manifestTypes = manifest.ScriptTypes;
        ValidateResolvedLayoutOwners(
            module,
            manifest.ScriptTypes,
            manifest.ReferenceTypes);
        EmbedOwnerLayoutMetadata(
            module,
            manifest.ScriptTypes,
            manifest.ReferenceTypes);
        PatchGeneratedLayoutPlaceholders(
            module,
            manifest.ScriptTypes,
            manifest.ReferenceTypes);

        List<CanonicalTypeMetadata> scriptsAndBases = manifestTypes.Concat(inheritableBases).ToList();
        ValidateInheritedLayouts(module, scriptsAndBases);
        List<ReferenceObjectWeavePlan> referenceObjectPlans =
            BuildReferenceObjectPlans(module, manifest.ReferenceTypes);
        if (scriptsAndBases.Count == 0 && referenceObjectPlans.Count == 0)
        {
            return false;
        }

        var plan = BuildPlan(module, scriptsAndBases);
        var arrayPlan = BuildArrayPlan(module, manifestTypes);
        var listPlan = BuildListPlan(module, manifestTypes);
        var dictionaryPlan = BuildDictionaryPlan(module, manifestTypes);
        var setPlan = BuildSetPlan(module, manifestTypes);
        var aggregatePlan = BuildAggregatePlan(module, manifestTypes);
        var api = new WeaveApi(module);

        // Create the replacement properties and array forwarders before rewriting
        // call sites: the rewrite substitutes the accessor references produced here.
        // Capture the set of method bodies to rewrite up front so the freshly added
        // accessor/forwarder bodies (which contain no woven field access) are never
        // themselves scanned.
        var methodsToRewrite = module.GetTypes()
            .SelectMany(t => t.Methods)
            .Where(m => m.HasBody)
            .ToList();

        var allArrayPlans = new Dictionary<FieldDefinition, WovenArrayField>(arrayPlan);
        var allAggregatePlans = new Dictionary<FieldDefinition, WovenAggregateField>(
            aggregatePlan);
        foreach (ReferenceObjectWeavePlan referencePlan in referenceObjectPlans)
        {
            foreach (ReferenceArrayFieldPlan field in referencePlan.Arrays)
            {
                allArrayPlans.TryAdd(field.Woven.Field, field.Woven);
            }
            foreach (WovenAggregateField aggregate in referencePlan.Aggregates)
            {
                allAggregatePlans.TryAdd(aggregate.Field, aggregate);
            }
        }

        ValidateConstructorFieldStores(
            methodsToRewrite,
            plan.Values,
            arrayPlan.Values,
            listPlan.Values,
            dictionaryPlan.Values,
            setPlan.Values,
            aggregatePlan.Values);

        List<AggregateMutationRewrite> aggregateMutationRewrites =
            PlanAggregateMutations(methodsToRewrite, allAggregatePlans);

        // Managed-address lowering must be proven against the pristine compiler
        // IL. The ordinary field/collection rewrites below preserve aggregate
        // stack effects, but they erase the ldflda/ldelema roots and therefore
        // cannot serve as an escape proof after the fact.
        List<ScalarAddressRewrite> scalarAddressRewrites =
            PlanScalarAddressRewrites(methodsToRewrite, plan);
        List<ArrayAddressRewrite> arrayAddressRewrites =
            PlanArrayAddressRewrites(methodsToRewrite, allArrayPlans);
        var referenceScratchPlan = new Dictionary<FieldDefinition, WovenField>();
        foreach (WovenField field in referenceObjectPlans
                     .SelectMany(owner => owner.Fields.Select(item => item.Woven)
                         .Concat(owner.DynamicStrings.Select(item => item.Woven))))
        {
            referenceScratchPlan.TryAdd(field.Field, field);
        }
        List<MethodDefinition> nonConstructorMethods = methodsToRewrite
            .Where(method => !method.IsConstructor || method.IsStatic)
            .ToList();
        List<ScalarAddressRewrite> referenceScratchAddressRewrites =
            PlanScalarAddressRewrites(nonConstructorMethods, referenceScratchPlan);

        foreach (WovenField woven in plan.Values)
        {
            CreateProperty(module, api, woven);
        }

        foreach (WovenArrayField woven in arrayPlan.Values)
        {
            CreateArrayForwarders(module, api, woven);
        }

        foreach (WovenListField woven in listPlan.Values)
        {
            CreateListForwarders(module, api, woven);
        }

        foreach (WovenDictionaryField woven in dictionaryPlan.Values)
        {
            CreateDictionaryForwarders(module, api, woven);
        }

        foreach (WovenSetField woven in setPlan.Values)
        {
            CreateSetForwarders(module, api, woven);
        }

        foreach (WovenAggregateField woven in aggregatePlan.Values)
        {
            CreateAggregateField(module, api, woven);
        }

        ApplyReferenceAttachmentPlans(module, api, referenceObjectPlans);

        var allListPlans = new Dictionary<FieldDefinition, WovenListField>(listPlan);
        var allDictionaryPlans =
            new Dictionary<FieldDefinition, WovenDictionaryField>(dictionaryPlan);
        var allSetPlans = new Dictionary<FieldDefinition, WovenSetField>(setPlan);
        foreach (ReferenceObjectWeavePlan referencePlan in referenceObjectPlans)
        {
            foreach (ReferenceListFieldPlan field in referencePlan.Lists)
            {
                allListPlans.TryAdd(field.Woven.Field, field.Woven);
            }
            foreach (ReferenceDictionaryFieldPlan field in referencePlan.Dictionaries)
            {
                allDictionaryPlans.TryAdd(field.Woven.Field, field.Woven);
            }
            foreach (ReferenceSetFieldPlan field in referencePlan.Sets)
            {
                allSetPlans.TryAdd(field.Woven.Field, field.Woven);
            }
        }

        // Rewrite array element/length/whole-array access first (it fuses the
        // ldfld+ldelem/stelem/ldlen pairs by stack simulation over the pristine
        // stream), then the List<T> live-view access (also stack-simulated), then the
        // scalar/reference/string field access. The three rewrites touch disjoint
        // fields, and each mutation preserves per-instruction net stack effects, so
        // their order does not affect the others' analysis.
        RewriteArrayFieldAccess(methodsToRewrite, allArrayPlans, arrayAddressRewrites);
        RewriteListFieldAccess(module, api, methodsToRewrite, allListPlans);
        RewriteDictionaryFieldAccess(module, api, methodsToRewrite, allDictionaryPlans);
        RewriteSetFieldAccess(module, api, methodsToRewrite, allSetPlans);
        RewriteFieldAccess(methodsToRewrite, plan, scalarAddressRewrites);
        RewriteReferenceScratchFieldAccess(
            methodsToRewrite,
            referenceScratchPlan,
            referenceScratchAddressRewrites);
        RewriteAggregateFieldAccess(
            module, api, methodsToRewrite, allAggregatePlans, aggregateMutationRewrites);
        var fieldTokenGetters = new Dictionary<FieldDefinition, MethodDefinition?>();
        foreach (WovenField woven in plan.Values)
        {
            fieldTokenGetters[woven.Field] = woven.Getter;
        }
        foreach (WovenAggregateField woven in aggregatePlan.Values)
        {
            fieldTokenGetters[woven.Field] = woven.Getter;
        }
        foreach (FieldDefinition field in arrayPlan.Keys
            .Concat(listPlan.Keys)
            .Concat(dictionaryPlan.Keys)
            .Concat(setPlan.Keys))
        {
            fieldTokenGetters[field] = null;
        }
        RewriteFieldTokens(methodsToRewrite, fieldTokenGetters);
        List<MethodDefinition> rewrittenAndGeneratedMethods = module.GetTypes()
            .SelectMany(type => type.Methods)
            .Where(method => method.HasBody)
            .ToList();
        ExpandShortBranches(rewrittenAndGeneratedMethods);
        ValidateControlFlowTargets(rewrittenAndGeneratedMethods);

        // Remove the backing fields only after every call site was rewritten.
        foreach (WovenField woven in plan.Values)
        {
            woven.DeclaringType.Fields.Remove(woven.Field);
        }

        foreach (WovenArrayField woven in arrayPlan.Values)
        {
            woven.DeclaringType.Fields.Remove(woven.Field);
        }

        foreach (WovenListField woven in listPlan.Values)
        {
            woven.DeclaringType.Fields.Remove(woven.Field);
        }

        foreach (WovenDictionaryField woven in dictionaryPlan.Values)
        {
            woven.DeclaringType.Fields.Remove(woven.Field);
        }

        foreach (WovenSetField woven in setPlan.Values)
        {
            woven.DeclaringType.Fields.Remove(woven.Field);
        }

        foreach (WovenAggregateField woven in aggregatePlan.Values)
        {
            woven.DeclaringType.Fields.Remove(woven.Field);
        }

        StampWovenFieldAttributes(
            module,
            api,
            scriptsAndBases.Concat(manifest.ReferenceTypes).ToArray());
        return true;
    }

    private static string? ReadManifestJson(ModuleDefinition module, string constName = ManifestConstName)
    {
        TypeDefinition? manifestType = module.GetType(ManifestTypeFullName);
        FieldDefinition? jsonField = manifestType?.Fields
            .FirstOrDefault(f => f.Name == constName && f.IsLiteral);
        return jsonField?.Constant as string;
    }

    /// <summary>
    /// Abstract bases this assembly weaves for scripts deriving from them. They have no
    /// registration or packet layout of their own, so they stay out of the main manifest.
    /// </summary>
    private static IReadOnlyList<CanonicalTypeMetadata> ReadInheritableBases(ModuleDefinition module)
    {
        string? json = ReadManifestJson(module, InheritableBasesConstName);
        return json is null
            ? Array.Empty<CanonicalTypeMetadata>()
            : ShippedMetadataCanonicalizer.Parse(
                json,
                module.Assembly.Name.FullName + " (inheritable bases)",
                enforceShippedContracts: false).ScriptTypes;
    }

    private static void ExpandShortBranches(IEnumerable<MethodDefinition> methods)
    {
        foreach (MethodDefinition method in methods)
        {
            foreach (Instruction instruction in method.Body.Instructions)
            {
                instruction.OpCode = instruction.OpCode.Code switch
                {
                    Code.Br_S => OpCodes.Br,
                    Code.Brfalse_S => OpCodes.Brfalse,
                    Code.Brtrue_S => OpCodes.Brtrue,
                    Code.Beq_S => OpCodes.Beq,
                    Code.Bge_S => OpCodes.Bge,
                    Code.Bge_Un_S => OpCodes.Bge_Un,
                    Code.Bgt_S => OpCodes.Bgt,
                    Code.Bgt_Un_S => OpCodes.Bgt_Un,
                    Code.Ble_S => OpCodes.Ble,
                    Code.Ble_Un_S => OpCodes.Ble_Un,
                    Code.Blt_S => OpCodes.Blt,
                    Code.Blt_Un_S => OpCodes.Blt_Un,
                    Code.Bne_Un_S => OpCodes.Bne_Un,
                    Code.Leave_S => OpCodes.Leave,
                    _ => instruction.OpCode,
                };
            }
        }
    }

    private static void ValidateControlFlowTargets(IEnumerable<MethodDefinition> methods)
    {
        foreach (MethodDefinition method in methods)
        {
            var instructions = new HashSet<Instruction>(method.Body.Instructions);
            foreach (Instruction instruction in method.Body.Instructions)
            {
                if (instruction.Operand is Instruction target && !instructions.Contains(target))
                {
                    throw new WeaverException(
                        $"rewrite produced orphan control-flow target in '{method.FullName}': " +
                        $"IL_{instruction.Offset:x4} {instruction.OpCode.Name} targets removed " +
                        $"IL_{target.Offset:x4} {target.OpCode.Name}.");
                }
                if (instruction.Operand is Instruction[] targets)
                {
                    Instruction? orphan = targets.FirstOrDefault(target => !instructions.Contains(target));
                    if (orphan is not null)
                    {
                        throw new WeaverException(
                            $"rewrite produced orphan switch target in '{method.FullName}': " +
                            $"IL_{instruction.Offset:x4} targets removed IL_{orphan.Offset:x4}.");
                    }
                }
            }
            foreach (ExceptionHandler handler in method.Body.ExceptionHandlers)
            {
                foreach (Instruction? boundary in new[]
                         {
                             handler.TryStart,
                             handler.TryEnd,
                             handler.HandlerStart,
                             handler.HandlerEnd,
                             handler.FilterStart,
                         })
                {
                    if (boundary is not null && !instructions.Contains(boundary))
                    {
                        throw new WeaverException(
                            $"rewrite produced orphan exception-region boundary in '{method.FullName}' " +
                            $"at removed IL_{boundary.Offset:x4} {boundary.OpCode.Name}.");
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Manifest
    // ------------------------------------------------------------------

}
