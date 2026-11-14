namespace Acacia.Weaver.Passes;

internal static class ManagedTypeNames
{
    internal const string EngineNamespacePrefix = "Acacia.Engine.";
    internal const string EngineInterfacePrefix = EngineNamespacePrefix + "I";
    internal const string SerializationNamespacePrefix =
        EngineNamespacePrefix + "Serialization.";

    internal const string AcaciaData = EngineNamespacePrefix + "AcaciaData";
    internal const string AcaciaReferenceAggregateDecoder =
        SerializationNamespacePrefix + "AcaciaReferenceAggregateDecoder`1";
    internal const string AcaciaReferenceObject =
        EngineNamespacePrefix + "IAcaciaReferenceObject";
    internal const string AcaciaReferencePayloadWriter =
        SerializationNamespacePrefix + "AcaciaReferencePayloadWriter";
    internal const string AcaciaReferenceValueEncoder =
        SerializationNamespacePrefix + "AcaciaReferenceValueEncoder`1";
    internal const string AcaciaReferenceValueResolver =
        SerializationNamespacePrefix + "AcaciaReferenceValueResolver";
    internal const string AcaciaReferenceValueWriter =
        SerializationNamespacePrefix + "AcaciaReferenceValueWriter";
    internal const string AcaciaScript = EngineNamespacePrefix + "AcaciaScript";
    internal const string AcaciaScript2D = EngineNamespacePrefix + "AcaciaScript2D";
    internal const string AcaciaScript3D = EngineNamespacePrefix + "AcaciaScript3D";
    internal const string AcaciaScriptDictionary =
        EngineNamespacePrefix + "AcaciaScriptDictionary`2";
    internal const string AcaciaScriptHashSet =
        EngineNamespacePrefix + "AcaciaScriptHashSet`1";
    internal const string AcaciaScriptList = EngineNamespacePrefix + "AcaciaScriptList`1";
    internal const string AcaciaWeavedAttribute =
        EngineNamespacePrefix + "AcaciaWeavedAttribute";
    internal const string AcaciaWovenFieldsAttribute =
        EngineNamespacePrefix + "AcaciaWovenFieldsAttribute";
    internal const string AssetRef = EngineNamespacePrefix + "AssetRef`1";
    internal const string Component = EngineNamespacePrefix + "Component";
    internal const string ExecutionOrderAttribute =
        EngineNamespacePrefix + "ExecutionOrderAttribute";
    internal const string GeneratedDescriptorManifest =
        EngineNamespacePrefix + "GeneratedDescriptorManifest";
    internal const string GeneratedReferenceFactoryRegistration =
        EngineNamespacePrefix + "GeneratedReferenceFactoryRegistration";
    internal const string IAwake = EngineNamespacePrefix + "IAwake";
    internal const string IFixedUpdate = EngineNamespacePrefix + "IFixedUpdate";
    internal const string ILateUpdate = EngineNamespacePrefix + "ILateUpdate";
    internal const string IOnApplicationFocusGained =
        EngineNamespacePrefix + "IOnApplicationFocusGained";
    internal const string IOnApplicationFocusLost =
        EngineNamespacePrefix + "IOnApplicationFocusLost";
    internal const string IOnApplicationQuit = EngineNamespacePrefix + "IOnApplicationQuit";
    internal const string IOnDestroy = EngineNamespacePrefix + "IOnDestroy";
    internal const string IOnDisable = EngineNamespacePrefix + "IOnDisable";
    internal const string IOnEnable = EngineNamespacePrefix + "IOnEnable";
    internal const string IStart = EngineNamespacePrefix + "IStart";
    internal const string IUpdate = EngineNamespacePrefix + "IUpdate";
    internal const string Node = EngineNamespacePrefix + "Node";
    internal const string ReferenceAttachment = EngineNamespacePrefix + "ReferenceAttachment";
    internal const string ReferenceAttribute = EngineNamespacePrefix + "ReferenceAttribute";
    internal const string RequireComponentAttribute =
        EngineNamespacePrefix + "RequireComponentAttribute";
    /// <summary>
    /// Namespace of the storage classes the generator emits for reference implementations
    /// declared in another assembly; the generator spells it the same way.
    /// </summary>
    internal const string ForeignReferenceStorageNamespace = "Acacia.Generated.ForeignReferences";

    /// <summary>The storage class name for the implementation with canonical type id <paramref name="typeId"/>.</summary>
    internal static string ForeignReferenceStorageName(ulong typeId) =>
        "Reference_" + typeId.ToString("X16", System.Globalization.CultureInfo.InvariantCulture);

    internal const string ScriptReferenceRuntime =
        EngineNamespacePrefix + "ScriptReferenceRuntime";
    internal const string ScriptRegistration = EngineNamespacePrefix + "ScriptRegistration";
    internal const string ScriptRuntime = EngineNamespacePrefix + "ScriptRuntime";
    internal const string ScriptStringFieldCache =
        EngineNamespacePrefix + "ScriptStringFieldCache";
    internal const string SerializeFieldAttribute =
        EngineNamespacePrefix + "SerializeFieldAttribute";
}
