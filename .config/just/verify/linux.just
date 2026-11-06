# Local CI source isolation, worker lifecycle and retained artifact contracts.
[group("linux")]
[metadata("id=linux.local-ci-tests", "timeout=300", "host=linux")]
linux-local-ci-tests:
    just ci::test
