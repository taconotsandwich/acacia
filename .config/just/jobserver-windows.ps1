param(
    [int]$Jobs,
    [string]$Bash,
    [string]$EncodedArguments
)
$ErrorActionPreference = "Stop"
if ($Jobs -lt 1) { throw "jobserver requires a positive job count" }

$inherited = $env:CARGO_MAKEFLAGS
if ($inherited -notmatch "(^|\s)--jobserver-auth=") { $inherited = $env:MAKEFLAGS }
$semaphore = $null
if ($inherited -match "(^|\s)--jobserver-auth=") {
    $env:CARGO_MAKEFLAGS = $inherited
}
else {
    $name = "acacia-check-" + [Guid]::NewGuid().ToString("N")
    $semaphore = [Threading.Semaphore]::new(($Jobs - 1), [int]::MaxValue, $name)
    $env:CARGO_MAKEFLAGS = "-j --jobserver-auth=$name"
}
$launcher = $null
$status = 1
try {
    # Cargo can return its implicit token while idle, then reacquire it.
    $env:ACACIA_CHECK_ARGUMENTS = $EncodedArguments
    $launcher = [IO.Path]::GetTempFileName()
    # Reconstruct argv in Bash, avoiding PowerShell's native argument marshalling.
    $script = @'
set -eu
args=()
while IFS= read -r -d '' item; do args+=("$item"); done < <(
    jq -jn --arg encoded "$ACACIA_CHECK_ARGUMENTS" '$encoded | @base64d | fromjson | .[] | ., "\u0000"'
)
[ "${#args[@]}" -gt 0 ] || exit 2
unset ACACIA_CHECK_ARGUMENTS
exec "$BASH" "${args[@]}"
'@
    [IO.File]::WriteAllText($launcher, $script.Replace([string][char]13, ""), [Text.UTF8Encoding]::new($false))
    & $Bash $launcher
    $status = $LASTEXITCODE
}
finally {
    if ($semaphore) { $semaphore.Dispose() }
    if ($launcher) { Remove-Item -LiteralPath $launcher -Force }
}
exit $status
