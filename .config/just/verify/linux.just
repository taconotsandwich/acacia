# Local CI source isolation, worker lifecycle and retained artifact contracts.
[private]
[group("linux")]
[metadata("id=linux.local-ci-tests", "timeout=600", "host=linux")]
linux-local-ci-tests:
    just ci::test
