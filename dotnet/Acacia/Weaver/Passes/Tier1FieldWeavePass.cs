using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

/// <summary>
/// Weaves every Tier-1 serialized script field into an ECS-blob-backed property.
/// </summary>
/// <remarks>
/// For each <c>AcaciaScript</c> subclass the source generator recorded in the
/// baked <c>Acacia.Generated.EcsFieldManifest</c>, and for each of that type's
/// fixed value fields (numeric, bool, enum, or vector — everything except the
/// asset/node/component reference fields, which stay managed and keep their
/// generated copy-sync), this pass:
/// <list type="bullet">
/// <item><description>removes the backing field;</description></item>
/// <item><description>adds a property with the field's <em>exact</em> name whose
/// getter and setter read and write the entity's ECS field blob at the field's
/// baked byte offset through <c>AcaciaScript.GetScriptFieldBlobSpan()</c> and
/// <c>System.Runtime.CompilerServices.Unsafe.ReadUnaligned/WriteUnaligned</c>, so
/// the debugger, reflection, and JSON observe the live blob value and a stale
/// <c>Type.GetField(name)</c> returns <c>null</c> (the intended loud break);</description></item>
/// <item><description>rewrites every <c>ldfld</c>/<c>stfld</c> of the field in the
/// whole module to the property accessors — including the declaring type's own
/// methods and, crucially, its constructors, where a field-initializer store is
/// discarded (the blob, filled from the scene TOML or zeroed on a fresh attach,
/// is authoritative, so a constructor must not write a not-yet-attached blob);</description></item>
/// <item><description>errors loudly on <c>ldflda</c> of a woven field (taking a
/// field by address is the read-modify-writeback shape a later stage handles).</description></item>
/// </list>
/// The field offsets are computed from the same manifest and the same repr(C)
/// layout the FieldScanner runs, so the woven property offset, the generated
/// <c>&lt;Type&gt;Fields</c> overlay struct offset, the FieldScanner's
/// <c>field_map.bin</c> offset, and the native blob offset all agree by
/// construction. The per-type woven table (name, offset, size, tag) is recorded
/// in an <c>[AcaciaWovenFields]</c> attribute on each rewritten type.
/// </remarks>
public sealed class Tier1FieldWeavePass : IWeaverPass
{
    private const string EngineAssemblyName = "Acacia.Engine";
    private const string AcaciaScriptFullName = "Acacia.Engine.AcaciaScript";
    private const string ManifestTypeFullName = "Acacia.Generated.EcsFieldManifest";
    private const string ManifestConstName = "Json";
    private const string GetBlobSpanMethodName = "GetScriptFieldBlobSpan";
    private const string WovenFieldsAttributeFullName = "Acacia.Engine.AcaciaWovenFieldsAttribute";

    /// <summary>
    /// ECS value type tags occupy 0..12; reference tags (asset=17, node/component
    /// =18) sit above. Only value tags are blob-backed properties; reference
    /// fields stay managed with their generated sync.
    /// </summary>
    private const byte MaxValueTypeTag = 12;

    public string Name => "tier1-field-weave";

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

        var manifestTypes = ParseManifest(manifestJson);
        if (manifestTypes.Count == 0)
        {
            return false;
        }

        var plan = BuildPlan(context, module, manifestTypes);
        if (plan.Count == 0)
        {
            return false;
        }

        var api = new WeaveApi(module);

        // Create the replacement properties before rewriting call sites: the
        // rewrite substitutes the accessor references produced here. Capture the
        // set of method bodies to rewrite up front so the freshly added accessor
        // bodies (which contain no field access) are never themselves scanned.
        var methodsToRewrite = module.GetTypes()
            .SelectMany(t => t.Methods)
            .Where(m => m.HasBody)
            .ToList();

        foreach (WovenField woven in plan.Values)
        {
            CreateProperty(module, api, woven);
        }

        RewriteFieldAccess(methodsToRewrite, plan);

        // Remove the backing fields only after every call site was rewritten.
        foreach (WovenField woven in plan.Values)
        {
            woven.DeclaringType.Fields.Remove(woven.Field);
        }

        StampWovenFieldAttributes(module, api, plan.Values);
        return true;
    }

    // ------------------------------------------------------------------
    // Manifest
    // ------------------------------------------------------------------

    private static string? ReadManifestJson(ModuleDefinition module)
    {
        TypeDefinition? manifestType = module.GetType(ManifestTypeFullName);
        FieldDefinition? jsonField = manifestType?.Fields
            .FirstOrDefault(f => f.Name == ManifestConstName && f.IsLiteral);
        return jsonField?.Constant as string;
    }

    private static List<ManifestType> ParseManifest(string json)
    {
        using var document = JsonDocument.Parse(json);
        JsonElement root = document.RootElement;

        int schemaVersion = root.GetProperty("schemaVersion").GetInt32();
        if (schemaVersion != 1)
        {
            throw new WeaverException(
                $"unsupported ECS field manifest schema version {schemaVersion}; the weaver targets " +
                "schema version 1. The source generator and the weaver are out of step.");
        }

        var types = new List<ManifestType>();
        foreach (JsonElement typeElement in root.GetProperty("types").EnumerateArray())
        {
            string fullName = typeElement.GetProperty("fullName").GetString()
                ?? throw new WeaverException("ECS field manifest type is missing fullName.");

            var fixedFields = new List<ManifestField>();
            foreach (JsonElement fieldElement in typeElement.GetProperty("fixedFields").EnumerateArray())
            {
                fixedFields.Add(new ManifestField(
                    fieldElement.GetProperty("name").GetString()
                        ?? throw new WeaverException($"ECS fixed field in {fullName} is missing name."),
                    fieldElement.GetProperty("size").GetInt32(),
                    fieldElement.GetProperty("align").GetInt32(),
                    (byte)fieldElement.GetProperty("typeTag").GetInt32()));
            }

            types.Add(new ManifestType(fullName, fixedFields));
        }

        return types;
    }

    /// <summary>
    /// Reproduces the FieldScanner's repr(C) layout over the manifest's fixed
    /// fields, byte-for-byte, so the woven offsets equal the authoritative ones.
    /// Returns the byte offset of each fixed field, parallel to
    /// <paramref name="fields"/>.
    /// </summary>
    private static int[] ComputeLayout(IReadOnlyList<ManifestField> fields)
    {
        var offsets = new int[fields.Count];
        int offset = 0;
        for (int i = 0; i < fields.Count; i++)
        {
            int align = fields[i].Align;
            int padding = (align - (offset % align)) % align;
            offset += padding;
            offsets[i] = offset;
            offset += fields[i].Size;
        }

        return offsets;
    }

    // ------------------------------------------------------------------
    // Plan
    // ------------------------------------------------------------------

    private static Dictionary<FieldDefinition, WovenField> BuildPlan(
        WeaveContext context, ModuleDefinition module, List<ManifestType> manifestTypes)
    {
        // In-module type lookup normalizing Cecil's nested-type '/' separator to
        // the '.' the generator's fully-qualified names use.
        var typesByName = new Dictionary<string, TypeDefinition>(System.StringComparer.Ordinal);
        foreach (TypeDefinition type in module.GetTypes())
        {
            typesByName[type.FullName.Replace('/', '.')] = type;
        }

        var plan = new Dictionary<FieldDefinition, WovenField>();
        foreach (ManifestType manifestType in manifestTypes)
        {
            if (!typesByName.TryGetValue(manifestType.FullName, out TypeDefinition? scriptType))
            {
                throw new WeaverException(
                    $"ECS field manifest names type '{manifestType.FullName}', but no such type is " +
                    $"defined in assembly '{module.Assembly.Name.Name}'. The generated manifest and the " +
                    "compiled assembly are out of step; rebuild.");
            }

            int[] offsets = ComputeLayout(manifestType.FixedFields);
            for (int i = 0; i < manifestType.FixedFields.Count; i++)
            {
                ManifestField field = manifestType.FixedFields[i];
                if (field.Tag > MaxValueTypeTag)
                {
                    // Reference field (asset/node/component): stays managed with
                    // its generated copy-sync. Not woven.
                    continue;
                }

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, field.Name);
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists value field '{field.Name}' on '{manifestType.FullName}', " +
                        "but no such instance field exists on the type or its base chain. The generated " +
                        "manifest and the compiled assembly are out of step; rebuild.");
                }

                (TypeDefinition declaring, FieldDefinition definition) = located.Value;

                if (declaring.Module != module)
                {
                    // The field is inherited from a base type in another assembly,
                    // which was woven when that assembly was built. Its blob offset
                    // there may differ from this derived type's layout (derived-first
                    // ordering), so re-weaving here is unsound. Cross-assembly
                    // inherited value fields are a later stage; surface the gap and
                    // leave the inherited accessor to serve the base's offset.
                    context.Diagnostics.Add(
                        $"Acacia.Weaver : warning ACACIAWEAVE011 : script '{manifestType.FullName}' inherits " +
                        $"serialized value field '{field.Name}' from '{declaring.FullName}' in another " +
                        "assembly; cross-assembly inherited field weaving is not yet supported, so this " +
                        "field's ECS-blob offset in the derived type is not re-woven.");
                    continue;
                }

                if (plan.TryGetValue(definition, out WovenField? existing))
                {
                    if (existing.Offset != offsets[i])
                    {
                        throw new WeaverException(
                            $"serialized field '{declaring.FullName}.{field.Name}' resolves to inconsistent " +
                            $"blob offsets ({existing.Offset} vs {offsets[i]}) across the concrete script types " +
                            "that inherit it. A single baked property offset cannot satisfy a base value field " +
                            "whose subclasses reorder the blob; this inheritance shape is not supported.");
                    }

                    continue;
                }

                plan.Add(definition, new WovenField(declaring, definition, offsets[i], field.Size, field.Tag));
            }
        }

        return plan;
    }

    private static (TypeDefinition, FieldDefinition)? LocateField(TypeDefinition start, string name)
    {
        for (TypeDefinition? type = start; type is not null && type.FullName != AcaciaScriptFullName;)
        {
            FieldDefinition? field = type.Fields.FirstOrDefault(f => f.Name == name && !f.IsStatic);
            if (field is not null)
            {
                return (type, field);
            }

            type = type.BaseType?.Resolve();
        }

        return null;
    }

    // ------------------------------------------------------------------
    // Property synthesis
    // ------------------------------------------------------------------

    private static void CreateProperty(ModuleDefinition module, WeaveApi api, WovenField woven)
    {
        FieldDefinition field = woven.Field;
        TypeReference fieldType = field.FieldType;
        MethodAttributes visibility = AccessorVisibility(field);

        var getter = new MethodDefinition(
            "get_" + field.Name,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            fieldType);
        EmitGetterBody(module, api, getter, woven);
        woven.DeclaringType.Methods.Add(getter);

        var setter = new MethodDefinition(
            "set_" + field.Name,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, fieldType));
        EmitSetterBody(module, api, setter, woven);
        woven.DeclaringType.Methods.Add(setter);

        var property = new PropertyDefinition(field.Name, PropertyAttributes.None, fieldType)
        {
            GetMethod = getter,
            SetMethod = setter,
        };

        // Preserve the field's tooling attributes (SerializeField, Range, Tooltip,
        // Header, ...) by moving them onto the property so reflection-based tooling
        // still sees them on the same-named member.
        foreach (CustomAttribute attribute in field.CustomAttributes)
        {
            property.CustomAttributes.Add(attribute);
        }

        woven.DeclaringType.Properties.Add(property);
        woven.Getter = getter;
        woven.Setter = setter;
    }

    private static void EmitGetterBody(ModuleDefinition module, WeaveApi api, MethodDefinition getter, WovenField woven)
    {
        var span = new VariableDefinition(api.SpanByte);
        getter.Body.Variables.Add(span);
        getter.Body.InitLocals = true;

        ILProcessor il = getter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, api.GetBlobSpan);
        il.Emit(OpCodes.Stloc, span);
        il.Emit(OpCodes.Ldloca, span);
        il.Emit(OpCodes.Ldc_I4, woven.Offset);
        il.Emit(OpCodes.Call, api.SpanByteGetItem);

        var read = new GenericInstanceMethod(api.ReadUnaligned);
        read.GenericArguments.Add(module.ImportReference(woven.Field.FieldType));
        il.Emit(OpCodes.Call, read);
        il.Emit(OpCodes.Ret);
    }

    private static void EmitSetterBody(ModuleDefinition module, WeaveApi api, MethodDefinition setter, WovenField woven)
    {
        var span = new VariableDefinition(api.SpanByte);
        setter.Body.Variables.Add(span);
        setter.Body.InitLocals = true;

        ILProcessor il = setter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, api.GetBlobSpan);
        il.Emit(OpCodes.Stloc, span);
        il.Emit(OpCodes.Ldloca, span);
        il.Emit(OpCodes.Ldc_I4, woven.Offset);
        il.Emit(OpCodes.Call, api.SpanByteGetItem);
        il.Emit(OpCodes.Ldarg_1);

        var write = new GenericInstanceMethod(api.WriteUnaligned);
        write.GenericArguments.Add(module.ImportReference(woven.Field.FieldType));
        il.Emit(OpCodes.Call, write);
        il.Emit(OpCodes.Ret);
    }

    private static MethodAttributes AccessorVisibility(FieldDefinition field)
    {
        if (field.IsPublic)
        {
            return MethodAttributes.Public;
        }

        if (field.IsFamily)
        {
            return MethodAttributes.Family;
        }

        if (field.IsFamilyOrAssembly)
        {
            return MethodAttributes.FamORAssem;
        }

        if (field.IsFamilyAndAssembly)
        {
            return MethodAttributes.FamANDAssem;
        }

        if (field.IsAssembly)
        {
            return MethodAttributes.Assembly;
        }

        return MethodAttributes.Private;
    }

    // ------------------------------------------------------------------
    // Call-site rewrite
    // ------------------------------------------------------------------

    private static void RewriteFieldAccess(
        List<MethodDefinition> methods, Dictionary<FieldDefinition, WovenField> plan)
    {
        var ldfldaSites = new List<string>();

        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();

            // Snapshot: constructor stores insert an extra instruction, mutating
            // the live collection while we walk it.
            foreach (Instruction instruction in method.Body.Instructions.ToArray())
            {
                if (instruction.Operand is not FieldReference fieldReference)
                {
                    continue;
                }

                FieldDefinition? definition = fieldReference.Resolve();
                if (definition is null || !plan.TryGetValue(definition, out WovenField? woven))
                {
                    continue;
                }

                if (instruction.OpCode == OpCodes.Ldfld)
                {
                    instruction.OpCode = OpCodes.Call;
                    instruction.Operand = woven.Getter;
                }
                else if (instruction.OpCode == OpCodes.Stfld)
                {
                    if (isConstructor)
                    {
                        // A field initializer is a serialized default, not a blob
                        // write: the blob is not attached during construction. Drop
                        // the store, discarding the value then the target reference,
                        // and keep any side effects the operand expressions had.
                        instruction.OpCode = OpCodes.Pop;
                        instruction.Operand = null;
                        il.InsertAfter(instruction, il.Create(OpCodes.Pop));
                    }
                    else
                    {
                        instruction.OpCode = OpCodes.Call;
                        instruction.Operand = woven.Setter;
                    }
                }
                else if (instruction.OpCode == OpCodes.Ldflda)
                {
                    ldfldaSites.Add(
                        $"  {woven.DeclaringType.FullName}.{woven.Field.Name} taken by address in " +
                        $"{method.FullName} at IL_{instruction.Offset:x4}");
                }
            }
        }

        if (ldfldaSites.Count > 0)
        {
            throw new WeaverException(
                "a woven serialized field is taken by managed address (ldflda), which the read-" +
                "modify-writeback rewrite of a later stage handles; this stage cannot weave it soundly. " +
                "Refactor the site to read the whole value, mutate a local, and assign the property back:\n" +
                string.Join("\n", ldfldaSites));
        }
    }

    // ------------------------------------------------------------------
    // Woven-field metadata attribute
    // ------------------------------------------------------------------

    private static void StampWovenFieldAttributes(
        ModuleDefinition module, WeaveApi api, IEnumerable<WovenField> wovenFields)
    {
        foreach (var group in wovenFields
            .GroupBy(w => w.DeclaringType)
            .OrderBy(g => g.Key.FullName, System.StringComparer.Ordinal))
        {
            string table = string.Join(";", group
                .OrderBy(w => w.Offset)
                .Select(w => $"{w.Field.Name}:{w.Offset}:{w.Size}:{w.Tag}"));

            var attribute = new CustomAttribute(api.WovenFieldsAttributeCtor);
            attribute.ConstructorArguments.Add(
                new CustomAttributeArgument(module.TypeSystem.String, table));
            group.Key.CustomAttributes.Add(attribute);
        }
    }

    // ------------------------------------------------------------------
    // Model
    // ------------------------------------------------------------------

    private sealed record ManifestField(string Name, int Size, int Align, byte Tag);

    private sealed record ManifestType(string FullName, List<ManifestField> FixedFields);

    private sealed class WovenField
    {
        public WovenField(
            TypeDefinition declaringType, FieldDefinition field, int offset, int size, byte tag)
        {
            DeclaringType = declaringType;
            Field = field;
            Offset = offset;
            Size = size;
            Tag = tag;
        }

        public TypeDefinition DeclaringType { get; }
        public FieldDefinition Field { get; }
        public int Offset { get; }
        public int Size { get; }
        public byte Tag { get; }
        public MethodDefinition Getter { get; set; } = null!;
        public MethodDefinition Setter { get; set; } = null!;
    }

    // ------------------------------------------------------------------
    // Resolved engine / framework API, imported once per weave.
    // ------------------------------------------------------------------

    private sealed class WeaveApi
    {
        public WeaveApi(ModuleDefinition module)
        {
            GetBlobSpan = ResolveGetBlobSpan(module);

            // System.Span<byte> and its ref-returning indexer, referenced through
            // the module's own core library so no new reference is introduced.
            var spanOpen = new TypeReference(
                "System", "Span`1", module, module.TypeSystem.CoreLibrary)
            {
                IsValueType = true,
            };
            var spanParameter = new GenericParameter(spanOpen);
            spanOpen.GenericParameters.Add(spanParameter);

            var spanByte = new GenericInstanceType(spanOpen);
            spanByte.GenericArguments.Add(module.TypeSystem.Byte);
            SpanByte = spanByte;

            var getItem = new MethodReference("get_Item", new ByReferenceType(spanParameter), spanByte)
            {
                HasThis = true,
            };
            getItem.Parameters.Add(new ParameterDefinition(module.TypeSystem.Int32));
            SpanByteGetItem = getItem;

            var unsafeType = new TypeReference(
                "System.Runtime.CompilerServices", "Unsafe", module, module.TypeSystem.CoreLibrary);

            var read = new MethodReference("ReadUnaligned", module.TypeSystem.Void, unsafeType)
            {
                HasThis = false,
            };
            var readT = new GenericParameter("T", read);
            read.GenericParameters.Add(readT);
            read.ReturnType = readT;
            read.Parameters.Add(new ParameterDefinition(new ByReferenceType(module.TypeSystem.Byte)));
            ReadUnaligned = read;

            var write = new MethodReference("WriteUnaligned", module.TypeSystem.Void, unsafeType)
            {
                HasThis = false,
            };
            var writeT = new GenericParameter("T", write);
            write.GenericParameters.Add(writeT);
            write.Parameters.Add(new ParameterDefinition(new ByReferenceType(module.TypeSystem.Byte)));
            write.Parameters.Add(new ParameterDefinition(writeT));
            WriteUnaligned = write;

            WovenFieldsAttributeCtor = ResolveWovenFieldsAttributeCtor(module);
        }

        public MethodReference GetBlobSpan { get; }
        public TypeReference SpanByte { get; }
        public MethodReference SpanByteGetItem { get; }
        public MethodReference ReadUnaligned { get; }
        public MethodReference WriteUnaligned { get; }
        public MethodReference WovenFieldsAttributeCtor { get; }

        private static MethodReference ResolveGetBlobSpan(ModuleDefinition module)
        {
            TypeDefinition scriptType = ResolveEngineType(
                module, AcaciaScriptFullName, out bool local);
            MethodDefinition method = scriptType.Methods.FirstOrDefault(
                m => m.Name == GetBlobSpanMethodName && !m.IsStatic && m.Parameters.Count == 0)
                ?? throw new WeaverException(
                    $"'{AcaciaScriptFullName}' has no parameterless instance '{GetBlobSpanMethodName}'; the " +
                    "referenced engine assembly predates the field-weaver's blob accessor.");
            return local ? method : module.ImportReference(method);
        }

        private static MethodReference ResolveWovenFieldsAttributeCtor(ModuleDefinition module)
        {
            TypeDefinition attributeType = ResolveEngineType(
                module, WovenFieldsAttributeFullName, out bool local);
            MethodDefinition ctor = attributeType.Methods.FirstOrDefault(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 1)
                ?? throw new WeaverException(
                    $"'{WovenFieldsAttributeFullName}' has no single-argument constructor; the referenced " +
                    "engine assembly predates the field weaver.");
            return local ? ctor : module.ImportReference(ctor);
        }

        // The engine defines these types. When the engine weaves itself the types
        // live in the module being rewritten (no self-reference to resolve);
        // otherwise they come from the referenced engine implementation assembly.
        private static TypeDefinition ResolveEngineType(
            ModuleDefinition module, string fullName, out bool local)
        {
            TypeDefinition? inModule = module.GetType(fullName);
            if (inModule is not null)
            {
                local = true;
                return inModule;
            }

            local = false;
            AssemblyNameReference engineReference = module.AssemblyReferences
                .FirstOrDefault(reference => reference.Name == EngineAssemblyName)
                ?? throw new WeaverException(
                    $"target assembly '{module.Assembly.Name.Name}' neither defines nor references " +
                    $"'{fullName}' (no '{EngineAssemblyName}' reference); the field weaver cannot locate " +
                    "the engine type it rewrites against.");

            AssemblyDefinition engineAssembly;
            try
            {
                engineAssembly = module.AssemblyResolver.Resolve(engineReference);
            }
            catch (AssemblyResolutionException ex)
            {
                throw new WeaverException(
                    $"could not resolve '{EngineAssemblyName}' from the supplied reference paths; the field " +
                    "weaver needs the engine implementation assembly to import the blob accessor.",
                    ex);
            }

            return engineAssembly.MainModule.GetType(fullName)
                ?? throw new WeaverException(
                    $"'{EngineAssemblyName}' does not define '{fullName}'; the referenced engine assembly " +
                    "predates the field weaver.");
        }
    }
}
