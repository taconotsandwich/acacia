namespace Acacia.Weaver.Passes;

internal static class ManagedTypeNames
{
    internal const string EngineNamespacePrefix = "Acacia.Engine.";
    internal const string EngineInterfacePrefix = EngineNamespacePrefix + "I";
    internal const string CompilerServicesNamespacePrefix = EngineNamespacePrefix + "CompilerServices.";

    internal const string AcaciaDataAsset = EngineNamespacePrefix + "AcaciaDataAsset";
    internal const string AcaciaReferenceAggregateDecoder =
        CompilerServicesNamespacePrefix + "AcaciaReferenceAggregateDecoder`1";
    internal const string AcaciaReferenceObject = CompilerServicesNamespacePrefix + "IAcaciaReferenceObject";
    internal const string AcaciaReferencePayloadWriter =
        CompilerServicesNamespacePrefix + "AcaciaReferencePayloadWriter";
    internal const string AcaciaReferenceValueEncoder =
        CompilerServicesNamespacePrefix + "AcaciaReferenceValueEncoder`1";
    internal const string AcaciaReferenceValueResolver =
        CompilerServicesNamespacePrefix + "AcaciaReferenceValueResolver";
    internal const string AcaciaReferenceValueWriter = CompilerServicesNamespacePrefix + "AcaciaReferenceValueWriter";
    internal const string AcaciaScript = EngineNamespacePrefix + "AcaciaScript";
    internal const string AcaciaScript2D = EngineNamespacePrefix + "AcaciaScript2D";
    internal const string AcaciaScript3D = EngineNamespacePrefix + "AcaciaScript3D";
    internal const string AcaciaScriptDictionary = CompilerServicesNamespacePrefix + "AcaciaScriptDictionary`2";
    internal const string AcaciaScriptHashSet = CompilerServicesNamespacePrefix + "AcaciaScriptHashSet`1";
    internal const string AcaciaScriptList = CompilerServicesNamespacePrefix + "AcaciaScriptList`1";
    internal const string AcaciaWeavedAttribute = CompilerServicesNamespacePrefix + "AcaciaWeavedAttribute";
    internal const string AcaciaWovenFieldsAttribute = CompilerServicesNamespacePrefix + "AcaciaWovenFieldsAttribute";
    internal const string AssetRef = EngineNamespacePrefix + "AssetRef`1";
    internal const string Component = EngineNamespacePrefix + "Component";
    internal const string ExecutionOrderAttribute = EngineNamespacePrefix + "ExecutionOrderAttribute";
    internal const string GeneratedDescriptorManifest = EngineNamespacePrefix + "GeneratedDescriptorManifest";
    internal const string GeneratedReferenceFactoryRegistration =
        EngineNamespacePrefix + "GeneratedReferenceFactoryRegistration";
    internal const string IAwake = EngineNamespacePrefix + "IAwake";
    internal const string IFixedUpdate = EngineNamespacePrefix + "IFixedUpdate";
    internal const string ILateUpdate = EngineNamespacePrefix + "ILateUpdate";
    internal const string IOnApplicationFocusGained = EngineNamespacePrefix + "IOnApplicationFocusGained";
    internal const string IOnApplicationFocusLost = EngineNamespacePrefix + "IOnApplicationFocusLost";
    internal const string IOnApplicationQuit = EngineNamespacePrefix + "IOnApplicationQuit";
    internal const string IOnApplicationResumed = EngineNamespacePrefix + "IOnApplicationResumed";
    internal const string IOnApplicationSuspended = EngineNamespacePrefix + "IOnApplicationSuspended";
    internal const string IOnDestroy = EngineNamespacePrefix + "IOnDestroy";
    internal const string IOnDisable = EngineNamespacePrefix + "IOnDisable";
    internal const string IOnEnable = EngineNamespacePrefix + "IOnEnable";
    internal const string IOnLowMemory = EngineNamespacePrefix + "IOnLowMemory";
    internal const string IStart = EngineNamespacePrefix + "IStart";
    internal const string IUpdate = EngineNamespacePrefix + "IUpdate";
    internal const string Node = EngineNamespacePrefix + "Node";
    internal const string ReferenceAttachment = CompilerServicesNamespacePrefix + "ReferenceAttachment";
    internal const string ReferenceAttribute = EngineNamespacePrefix + "ReferenceAttribute";
    internal const string ReferenceLayoutId = CompilerServicesNamespacePrefix + "ReferenceLayoutId";
    internal const string ReferenceTypeId = CompilerServicesNamespacePrefix + "ReferenceTypeId";
    internal const string RequireComponentAttribute = EngineNamespacePrefix + "RequireComponentAttribute";
    internal const string ScriptReferenceRuntime = CompilerServicesNamespacePrefix + "ScriptReferenceRuntime";
    internal const string ScriptRegistration = EngineNamespacePrefix + "ScriptRegistration";
    internal const string ScriptRuntime = CompilerServicesNamespacePrefix + "ScriptRuntime";
    internal const string ScriptStringFieldCache = CompilerServicesNamespacePrefix + "ScriptStringFieldCache";
    internal const string SerializeFieldAttribute = EngineNamespacePrefix + "SerializeFieldAttribute";
}
