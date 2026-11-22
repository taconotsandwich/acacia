use super::*;

impl Reader<'_> {
    /// What the canonical Cargo selection admits, before following its tests.
    pub(super) fn package_tests(
        &self,
        package: &str,
        targets: &BTreeSet<ExecutingTarget>,
    ) -> BTreeSet<Site> {
        let analysis = self.analysis;
        let mut sites = BTreeSet::new();
        for target in targets {
            let (selected, custom) = match target {
                ExecutingTarget::Library => (Target::Library, false),
                ExecutingTarget::Binary(name) => (Target::Binary(name), false),
                ExecutingTarget::Example(name) => (Target::Example(name), false),
                ExecutingTarget::IntegrationTest(name) | ExecutingTarget::Bench(name) => {
                    (Target::Test(name), false)
                }
                ExecutingTarget::CustomHarness(name) => (Target::Test(name), true),
                _ => continue,
            };
            let Some(krate) = analysis.krate(package, selected) else {
                continue;
            };
            sites.extend(if custom {
                analysis.main(krate, &[], None)
            } else {
                analysis.tests(krate, every_test, None)
            });
        }
        sites
    }
}
