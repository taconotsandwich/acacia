### New Rules

Rule ID | Category | Severity | Notes
--------|----------|----------|-------
ACACIA001 | Acacia.Usage | Error | Callback interface requires specific base class
ACACIA002 | Acacia.Usage | Error | Unsupported ECS serialized field type
ACACIA003 | Acacia.Usage | Warning | Complex field type is not supported by NativeAOT serializer
ACACIA004 | Acacia.Usage | Error | Serialized script fields require a partial script class
ACACIA005 | Acacia.Usage | Error | Script class must be top-level and non-generic
ACACIA_TWEEN_001 | Acacia.Usage | Error | TweenBinding selector must target a float or Vector4 field
ACACIA101 | Acacia.Networking | Error | Unsupported [NetMessage] field type
ACACIA102 | Acacia.Networking | Error | [ServerRpc] / [ClientRpc] methods must return void
ACACIA103 | Acacia.Networking | Warning | [ServerOnly] / [ClientOnly] requires AcaciaScript
ACACIA104 | Acacia.Networking | Error | Unsupported [ServerRpc] / [ClientRpc] parameter type
