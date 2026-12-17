# Smoke check for the executable extracted from the Windows release ZIP.
[CmdletBinding()]
param([Parameter(Mandatory = $true)][string]$Executable)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http

function Read-WorkerLine {
    param([System.Diagnostics.Process]$Process)
    $read = $Process.StandardOutput.ReadLineAsync()
    if (-not $read.Wait(15000)) { throw 'Timed out reading packaged Worker stdout.' }
    return $read.Result
}

function Read-WorkerEvent {
    param([System.Diagnostics.Process]$Process, [string]$EventName, [string]$RunId)
    $line = Read-WorkerLine $Process
    if ($null -eq $line) { throw "Packaged Worker stdout ended before $EventName." }
    $event = ConvertFrom-Json -InputObject $line
    if ($event.event -cne $EventName -or $event.schema_version -ne 3 -or
        [string]::IsNullOrWhiteSpace($event.run_id) -or ($RunId -and $event.run_id -cne $RunId)) {
        throw "Unexpected packaged Worker event or identity while waiting for $EventName."
    }
    return $event
}

function Invoke-WorkerPost {
    param([System.Net.Http.HttpClient]$Client, [uri]$Uri, [string]$Body, [int]$ExpectedStatus)
    $content = [System.Net.Http.StringContent]::new($Body, [Text.Encoding]::UTF8, 'application/json')
    try {
        $response = $Client.PostAsync($Uri, $content).GetAwaiter().GetResult()
        try {
            if ([int]$response.StatusCode -ne $ExpectedStatus) {
                throw "Packaged Worker $($Uri.AbsolutePath) returned HTTP $([int]$response.StatusCode)."
            }
            return (ConvertFrom-Json -InputObject ($response.Content.ReadAsStringAsync().GetAwaiter().GetResult()))
        } finally {
            $response.Dispose()
        }
    } finally {
        $content.Dispose()
    }
}

$executablePath = (Resolve-Path -LiteralPath $Executable).Path
$handler = [System.Net.Http.HttpClientHandler]::new()
$handler.UseProxy = $false
$handler.AllowAutoRedirect = $false
$client = [System.Net.Http.HttpClient]::new($handler)
$client.Timeout = [TimeSpan]::FromSeconds(10)
$process = [System.Diagnostics.Process]::new()
$process.StartInfo.FileName = $executablePath
$process.StartInfo.Arguments = 'worker --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --control-port 0'
$process.StartInfo.UseShellExecute = $false
$process.StartInfo.RedirectStandardOutput = $true
$process.StartInfo.RedirectStandardError = $true
$process.StartInfo.CreateNoWindow = $true

$started = $false
try {
    $started = $process.Start()
    if (-not $started) { throw 'Unable to start the packaged Worker.' }
    $stderr = $process.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)

    $ready = Read-WorkerEvent $process 'ready'
    $endpoint = [regex]::Match($ready.command_url, '^(http://127\.0\.0\.1:[1-9][0-9]{0,4})/command$')
    if ($ready.mode -cne 'simulate' -or $ready.simulation_profile_id -cne 'loopback-v1' -or -not $endpoint.Success) {
        throw 'Packaged Worker did not advertise a local loopback simulation.'
    }
    $baseUrl = $endpoint.Groups[1].Value
    if ($ready.stop_url -cne "$baseUrl/stop" -or $ready.status_url -cne "$baseUrl/status") {
        throw 'Packaged Worker advertised inconsistent local control endpoints.'
    }

    # Query sends bytes and receives the looped-back bytes in one job.
    $query = @'
{"schema_version":3,"job_id":"release-smoke","command":"query","arguments":{"tx_hex":"00aaff","receive_mode":"fixed","expected_bytes":3}}
'@
    $job = Invoke-WorkerPost $client $ready.command_url $query 202
    if ($job.schema_version -ne 3 -or $job.run_id -cne $ready.run_id -or $job.status -cne 'accepted' -or
        $job.job_id -cne 'release-smoke' -or [string]::IsNullOrWhiteSpace($job.worker_job_id)) {
        throw 'Packaged Worker did not accept the loopback query.'
    }
    $null = Read-WorkerEvent $process 'job_accepted' $ready.run_id
    $null = Read-WorkerEvent $process 'job_started' $ready.run_id
    $finished = Read-WorkerEvent $process 'job_finished' $ready.run_id
    if ($finished.worker_job_id -cne $job.worker_job_id -or $finished.state -cne 'succeeded' -or
        $finished.ok -ne $true -or $finished.result.rx_hex -cne '00aaff' -or $finished.result.rx_bytes -ne 3) {
        throw 'Packaged Worker loopback query did not complete with the expected RX bytes.'
    }

    $stop = Invoke-WorkerPost $client $ready.stop_url '{"schema_version":3}' 200
    if ($stop.schema_version -ne 3 -or $stop.run_id -cne $ready.run_id -or $stop.status -cne 'accepted') {
        throw 'Packaged Worker did not accept stop.'
    }
    $null = Read-WorkerEvent $process 'stop_requested' $ready.run_id
    $summary = Read-WorkerEvent $process 'summary' $ready.run_id
    if ($summary.ok -ne $true -or $summary.exit_code -ne 0 -or $null -ne $summary.fatal_error -or
        $summary.accepted -ne 1 -or $summary.succeeded -ne 1 -or $summary.failed -ne 0) {
        throw 'Packaged Worker did not report a successful shutdown.'
    }
    if ($null -ne (Read-WorkerLine $process)) { throw 'Packaged Worker emitted stdout after its summary.' }
    if (-not $process.WaitForExit(5000) -or $process.ExitCode -ne 0 -or -not $stderr.Wait(5000)) {
        throw 'Packaged Worker did not exit cleanly.'
    }
} finally {
    try {
        if ($started -and -not $process.HasExited) {
            $process.Kill()
            if (-not $process.WaitForExit(5000)) { throw 'Unable to stop the packaged Worker.' }
        }
    } finally {
        $process.Dispose()
        $client.Dispose()
    }
}
