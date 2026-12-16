namespace Acacia.Engine.Tests;

// Top-level partial AcaciaScript subclasses so the BehaviourRegistrationGenerator
// (wired up as an Analyzer in the test csproj) accepts them. A general (base)
// script binds without a transform; a 3D script requires a Transform3D on its
// node and so throws from BindDimensionalTransform when bound to a bare entity
// that has none -- exactly the dimensional-mismatch case the containment
// guards against.
internal sealed partial class ContainmentGeneralScript : AcaciaScript { }
