### New Rules

Rule ID | Category | Severity | Notes
--------|----------|----------|-------
ACACIA001 | Acacia.Usage | Error | Callback interface requires specific base class
ACACIA002 | Acacia.Usage | Error | Unsupported ECS serialized field type
ACACIA004 | Acacia.Usage | Error | Serialized script fields require a partial script class
ACACIA005 | Acacia.Usage | Error | Script class must be top-level and non-generic
ACACIA006 | Acacia.Usage | Error | Referenced game assembly was not woven by Acacia
ACACIA007 | Acacia.Usage | Error | Constructor writes an ECS-backed serialized field
ACACIA008 | Acacia.Usage | Error | Unsupported native collection initializer
ACACIA009 | Acacia.Usage | Error | Invalid native serializable aggregate
ACACIA010 | Acacia.Usage | Error | Unsupported native aggregate initializer
ACACIA012 | Acacia.Usage | Error | Reference contract has a struct implementation
ACACIA013 | Acacia.Usage | Error | Unsupported reference contract or implementation
ACACIA014 | Acacia.Usage | Error | Invalid reference field initializer
ACACIA015 | Acacia.Usage | Error | Replicated field must use native ECS storage
ACACIA016 | Acacia.Usage | Error | Invalid script class attribute
ACACIA017 | Acacia.Usage | Error | Serialized field is hidden by a non-serialized field
ACACIA_TWEEN_001 | Acacia.Usage | Error | TweenBinding selector must target a float or Vector4 field
ACAPERSIST001 | Acacia.Persistence | Error | Unsupported persistence field type
ACAPERSIST002 | Acacia.Persistence | Error | Persistence type must be accessible to generated codecs
ACAPERSIST003 | Acacia.Persistence | Error | Nested persistence field type must be marked Serializable
ACASER002 | Acacia.Serialization | Error | Data asset [Reference] implementations need distinct short names
ACASER004 | Acacia.Serialization | Error | Data asset [Reference] implementation has a field named 'type'
ACACIA101 | Acacia.Networking | Error | Unsupported [NetMessage] field type
ACACIA102 | Acacia.Networking | Error | [ServerRpc] / [ClientRpc] methods must return void
ACACIA103 | Acacia.Networking | Warning | [ServerOnly] / [ClientOnly] requires AcaciaScript
ACACIA104 | Acacia.Networking | Error | Unsupported [ServerRpc] / [ClientRpc] parameter type
ACACIA105 | Acacia.Networking | Error | [NetMessage] payload must be a struct
ACACIA106 | Acacia.Networking | Error | [NetMessage] struct must implement INetMessage
ACACIA107 | Acacia.Networking | Error | Invalid script RPC declaration
ACACIA201 | Acacia.Behavior | Error | Behavior leaf method has an invalid signature
ACACIA202 | Acacia.Behavior | Error | Duplicate behavior leaf name
ACACIA203 | Acacia.Behavior | Error | Behavior leaf class must be partial
ACACIA301 | Acacia.Materials | Error | Invalid project material binding descriptor
ACACIA302 | Acacia.Materials | Error | Duplicate project material managed type
ACACIA401 | Acacia.Morphs | Error | Invalid morph binding descriptor
ACACIA402 | Acacia.Morphs | Error | Duplicate morph binding managed type
ACACIA501 | Acacia.Audio | Error | Invalid audio mixer configuration
ACACIA601 | Acacia.Testing | Error | Invalid project test declaration
ACACIA701 | Acacia.Editor | Error | Invalid editor declaration
ACACIA702 | Acacia.Editor | Error | Unsupported editor window state
ACACIA801 | Acacia.Input | Info | Input map has no FixedStep event
ACACIA802 | Acacia.Input | Error | Invalid input asset
ACACIA803 | Acacia.Input | Error | Input provider cannot be constructed
