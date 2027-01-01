/// The `DescriptorId` and every `FieldId` of `Camera3D`, spelled out.
///
/// These UUIDs are a cross-process contract: baked node files and the managed
/// side address this component and its fields by them. They are the values the
/// hand-written descriptor produced before the derive replaced it, so any
/// change to the descriptor key, the field names or the field order that would
/// silently re-seed them fails here instead.
pub(super) const DESCRIPTOR_PIN: &str = "\
key acacia.render3d.Camera3D
id 01bfae27-0bc1-51a8-9272-286fbf041589
field 0 ProjectionType
  id 4f342a36-2572-5b50-b032-161793492a18
field 1 Aspect
  id 651ebf50-f350-5b01-96b6-7f3b4ab59c07
field 2 OrthographicSize
  id 1c555e49-e421-5b64-9093-07c710fc5ae1
field 3 LensFieldOfView
  id 1cd7d9e3-7538-5878-8d55-0c1f79f7dc36
field 4 LensNearClip
  id 504a5244-46d4-518a-b22f-70b02c1d11b6
field 5 LensFarClip
  id 288fbdde-0ecc-50e2-9ff4-f49b53b340d2
field 6 LensSensorHeight
  id 103c2ea8-95c4-5197-b671-432367025543
field 7 LensAperture
  id ea75f06b-33f8-59ed-bd9a-24a5db632d6c
field 8 LensFocusDistance
  id 1e707505-77a2-5378-9c87-3efb875acca8
field 9 LensBladeCount
  id f8aaa27b-3730-5fad-adc1-ac0b8f6a536f
field 10 LensBladeRotation
  id 1121b1ab-9547-502c-a345-dd2890674f56
field 11 LensBladeCurvature
  id db976a1f-89a5-5a10-bf4f-35d341904289
field 12 ShutterTime
  id 5b58ba2c-49e7-531f-a8b9-44fa0e58873d
field 13 Iso
  id ec07df8c-980c-5df2-bde0-50310eaa1a2b
field 14 ExposureMode
  id 90c8b6ee-4d9c-5180-a13e-f43524195b41
field 15 ExposureEv100
  id b61c2127-8d27-50bd-a7e3-4e06db5176bc
field 16 ExposureCompensation
  id d170a1e8-a5d0-5d93-b81e-59977d697d5f
field 17 ExposureMetering
  id fd6ed769-6f71-55e3-b79a-9d5d88272597
field 18 ExposureMinEv100
  id baec178a-9654-561b-8a9b-7d709989c3ff
field 19 ExposureMaxEv100
  id ee2314e0-e0d1-5093-bbbc-cd8a6753b89d
field 20 ExposureLowPercent
  id 92f872cc-c32c-57b3-a986-df5b8e8689ec
field 21 ExposureHighPercent
  id 634ea697-fe90-5300-8e10-c815a3dd11d3
field 22 ExposureDarkToLightSpeed
  id f5377d88-c527-50bd-8d03-d33073bd5099
field 23 ExposureLightToDarkSpeed
  id 3ba9d58f-7e47-5b89-87db-d70735c1eebd
field 24 Priority
  id ca3c32ec-5814-5632-b517-1d8316052893
field 25 ClearMode
  id 694a1169-a890-55e7-8f7b-667a78216b1a
field 26 RenderType
  id e550819a-c6c8-5245-98ec-c702f5f1c60c
field 27 ClearColorR
  id a53aa5dd-eb94-590c-8ed2-22da80909d0e
field 28 ClearColorG
  id 4c6325a1-ff48-5f9d-a60f-7e9924d36cb5
field 29 ClearColorB
  id 0d7b7a29-05e8-5052-9f20-e0eeb6e03f89
field 30 ClearColorA
  id 8040d2c5-ee7d-50ec-94a9-4c9149685e53
field 31 ViewportX
  id 202c78c3-fdfa-5afa-8f04-9ce527616f77
field 32 ViewportY
  id 5ce1e91e-4e5e-567c-8b68-f4f9b4820663
field 33 ViewportWidth
  id 5e43cc99-d033-5225-bd67-2bf703e9bdf6
field 34 ViewportHeight
  id 017bdd01-87c5-5942-aa7f-ff9c1e2ee70c
field 35 CullingMask
  id 8bd19d4b-e437-58a2-bb04-64fc0cebe8d4
field 36 ZoneLayers
  id 5fd08d78-1056-5fa8-bfb6-3198b89401ec
field 37 TargetTexture
  id 8986dae4-f53b-51e9-8267-7a99050fe510
field 38 Renderer
  id 501419fa-5037-5a7e-8e7f-dfb428340f24
field 39 EnvironmentEffectsSky
  id af5d4c80-55e6-50e2-9b7d-3ac90834e92f
field 40 EnvironmentEffectsFog
  id a006a891-faf5-5a06-8451-4a68b23f08d9
field 41 EnvironmentEffectsClouds
  id f5230dff-c69c-5553-a296-9a913cedfb3e
field 42 EnvironmentEffectsWater
  id 7ad2f557-fe41-5180-9f82-60618f449ad6
field 43 ZoneAnchor
  id 20bef22c-1f86-5c74-ac23-cff15af18c64
";

/// The authored table a freshly added `Camera3D` starts from. It is not
/// `Camera3D::default()` re-encoded: a default camera is perspective, so the
/// orthographic-only key is absent.
pub(super) const DEFAULT_VALUE_PIN: &str = "\
table
  Aspect = float 1.7777778
  ClearColorA = float 1.0
  ClearColorB = float 0.0
  ClearColorG = float 0.0
  ClearColorR = float 0.0
  ClearMode = string \"Sky\"
  CullingMask = int 4294967295
  EnvironmentEffectsClouds = bool true
  EnvironmentEffectsFog = bool true
  EnvironmentEffectsSky = bool true
  EnvironmentEffectsWater = bool true
  ExposureCompensation = float 0.0
  ExposureDarkToLightSpeed = float 3.0
  ExposureEv100 = float 15.0
  ExposureHighPercent = float 90.0
  ExposureLightToDarkSpeed = float 1.0
  ExposureLowPercent = float 10.0
  ExposureMaxEv100 = float 18.0
  ExposureMetering = string \"Average\"
  ExposureMinEv100 = float -4.0
  ExposureMode = string \"ProjectDefault\"
  Iso = float 100.0
  LensAperture = float 2.8
  LensBladeCount = int 5
  LensBladeCurvature = float 0.0
  LensBladeRotation = float 0.0
  LensFarClip = float 1000.0
  LensFieldOfView = float 60.000004
  LensFocusDistance = float 10.0
  LensNearClip = float 0.1
  LensSensorHeight = float 24.0
  OrthographicSize = float 20.0
  Priority = int 0
  ProjectionType = string \"Perspective\"
  RenderType = string \"Base\"
  Renderer = string \"00000000-0000-0000-0000-000000000000\"
  ShutterTime = float 0.02
  TargetTexture = string \"\"
  ViewportHeight = float 1.0
  ViewportWidth = float 1.0
  ViewportX = float 0.0
  ViewportY = float 0.0
  ZoneAnchor = string \"\"
  ZoneLayers = int 4294967295
";
