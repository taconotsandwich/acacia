param(
    [int]$Jobs,
    [string]$Bash,
    [string]$EncodedArguments
)
$ErrorActionPreference = "Stop"
if ($Jobs -lt 1) { throw "jobserver requires a positive job count" }

$name = "acacia-check-" + [Guid]::NewGuid().ToString("N")
$semaphore = [Threading.Semaphore]::new(($Jobs - 1), [Math]::Max(1, ($Jobs - 1)), $name)
$status = 1
try {
    # Cargo opens the same named semaphore in every row. As on Unix, each
    # Cargo also owns an implicit token in addition to the shared pool.
    $env:CARGO_MAKEFLAGS = "-j --jobserver-auth=$name"
    $json = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($EncodedArguments))
    [string[]]$command = @($json | ConvertFrom-Json)
    & $Bash @command
    $status = $LASTEXITCODE
}
finally {
    $semaphore.Dispose()
}
exit $status
