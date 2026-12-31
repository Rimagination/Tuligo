# Windows x64 smoke test. Use a fresh artifact directory and only Windows on PATH.
[CmdletBinding()]
param([switch]$Gpu)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$work = Join-Path $root ("build/native-smoke-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
$exe = Join-Path $work 'tuligo-native.exe'
Copy-Item -LiteralPath (Join-Path $root 'dist/native/tuligo-native.exe') -Destination $exe

function Invoke-TuligoNativeCheck {
    param([string[]]$Arguments, [int]$Expected = 0)
    $response = & $exe @Arguments --json
    if ($LASTEXITCODE -ne $Expected) { throw "Failed $Arguments ($LASTEXITCODE). $response" }
    $data = ConvertFrom-Json -InputObject $response
    if ($data.ok -ne ($Expected -eq 0)) { throw "Inconsistent JSON status for $Arguments" }
    return $data.result
}

$previousPath = $env:Path
Push-Location -LiteralPath $work
try {
    $env:Path = "$env:SystemRoot\System32;$env:SystemRoot"
    $lamp = Join-Path $root 'examples/lamp'
    $null = Invoke-TuligoNativeCheck @('model', "$lamp/model.json", 'lamp.glb')
    $null = Invoke-TuligoNativeCheck @('model', "$lamp/model.json", 'lamp.glb') 1
    $report = Invoke-TuligoNativeCheck @('inspect', 'lamp.glb', "$lamp/rules.json", 'report.json')
    if ($report.summary.counts.match -ne 4) { throw 'Expected four measured dimensions' }
    $null = Invoke-TuligoNativeCheck @('preview', 'lamp.glb', 'proof.png', '--width', '256')
    if ((Get-Item -LiteralPath 'proof.png').Length -lt 100) { throw 'Empty preview' }
    $null = Invoke-TuligoNativeCheck @('example', 'project.json')
    $studyPlan = Invoke-TuligoNativeCheck @('studio', 'project.json', 'study', '--study', '--width','256','--spp','2','--check')
    if (!$studyPlan.checked_only -or $studyPlan.frames -ne 12 -or $studyPlan.timeline_frames -ne 48 -or
        $studyPlan.pixel_samples -ne (12 * 256 * $studyPlan.height * 2) -or (Test-Path 'study')) {
        throw 'Expected a CPU-only render plan with no output'
    }
    $box = (Invoke-TuligoNativeCheck @('guide', 'model')).input
    $box.parts[0] | Add-Member -NotePropertyName origin -NotePropertyValue @(0,0,1) -Force
    $assembly = (Invoke-TuligoNativeCheck @('guide', 'assembly')).input
    @{model=$box;rules=$assembly} | ConvertTo-Json -Depth 32 | Set-Content -LiteralPath 'floating.json' -Encoding utf8
    foreach ($mode in @('wireframe','all')) {
        $blocked = Invoke-TuligoNativeCheck @('studio','floating.json','floating','--mode',$mode,'--brief') 2
        if ($blocked.assembly.ungrounded_examples[0][0] -ne 'Base' -or (Test-Path 'floating')) {
            throw 'Unresolved assembly reached rendering or lost its component name'
        }
    }
    '{"projects":["floating.json"]}' | Set-Content -LiteralPath 'batch.json' -Encoding utf8
    $blocked = Invoke-TuligoNativeCheck @('batch','batch.json','blocked-batch','--check','--brief') 2
    if (!$blocked.checked_only -or !$blocked.review_required -or $blocked.project -ne 'floating.json' -or
        $blocked.report -or (Test-Path 'blocked-batch')) { throw 'Batch preflight lost the blocked project' }
    $plan = Invoke-TuligoNativeCheck @('timeline', 'project.json', 'poses.json')
    if ($plan.frames -ne 48) { throw 'Unexpected example duration' }
    $null = Invoke-TuligoNativeCheck @('example', 'bird.json', '--film')
    $cut = Invoke-TuligoNativeCheck @('film', 'bird.json', '--plan')
    if ($cut.frames -ne 168 -or $cut.clips.Count -ne 4 -or $cut.media_probed) {
        throw 'Expected a 7 second edit plan without opening media'
    }
    $bird = Get-Content -LiteralPath 'bird.json' -Raw | ConvertFrom-Json
    $bird.scenes.bird.model | ConvertTo-Json -Depth 64 | Set-Content -LiteralPath 'bird-model.json' -Encoding utf8
    $mesh = Invoke-TuligoNativeCheck @('model', 'bird-model.json', 'bird.glb')
    if ($mesh.triangles -lt 60000) { throw 'Unexpected organic mesh' }
    $null = Invoke-TuligoNativeCheck @('example', 'wind.json', '--paper')
    $null = Invoke-TuligoNativeCheck @('example', 'walk.json', '--walk')
    $walk = Invoke-TuligoNativeCheck @('gait', 'walk.json', 'poses-walk.json')
    if ($walk.bones -ne 17 -or $walk.frames -ne 96 -or !$walk.contact_checked) {
        throw 'Expected a two-leg contact solution for the walking actor'
    }
    $rig = Invoke-TuligoNativeCheck @('rig', 'walk.json', 'actor', '--frame', '18')
    if (!$rig.sole_check.passed -or !$rig.sole_check.L.vertex_pairs -or $rig.blended_vertices -le 0) {
        throw 'Expected actual shoe vertex contact and blended joint weights'
    }
    $null = Invoke-TuligoNativeCheck @('inspect', 'actor/Pose.glb')
    $play = @{glb='actor/Rig.glb';video=@{fps=24;animation=@{};keyframes=@(@{frame=0},@{frame=95})}}
    $play | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath 'replay.json' -Encoding utf8
    $null = Invoke-TuligoNativeCheck @('rig', 'replay.json', 'replayed', '--frame', '18')
    if ((Get-FileHash -LiteralPath 'replayed/Pose.glb').Hash -ne (Get-FileHash -LiteralPath 'actor/Pose.glb').Hash) {
        throw 'Reimported animation differs from generated pose'
    }
    $bad = Get-Content -LiteralPath 'project.json' -Raw | ConvertFrom-Json
    $bad.rules.rules[0].z_m = 10
    $bad | ConvertTo-Json -Depth 40 | Set-Content -LiteralPath 'bad.json' -Encoding utf8
    $null = Invoke-TuligoNativeCheck @('studio', 'bad.json', 'blocked') 2
    if (Test-Path -LiteralPath 'blocked') { throw 'Invalid geometry reached the renderer' }
    if ($Gpu) {
        $actor = Invoke-TuligoNativeCheck @('studio', 'walk.json', 'walk-study', '--study', '--width', '192', '--spp', '2')
        if (!$actor.rig.sole_check.passed -or $actor.metrics.resident_frames -ne ($actor.frames-1)) {
            throw 'Expected skinned character in a resident scene'
        }
        $preview = Invoke-TuligoNativeCheck @('film', 'bird.json', 'bird-test', '--study', '--width', '192', '--spp', '2')
        if (!$preview.study -or $preview.rendered_frames -lt 8 -or (Test-Path 'bird-test/film.mp4')) {
            throw 'Expected a sample of rendered organic shots without an encoder'
        }
        $wind = Invoke-TuligoNativeCheck @('studio','wind.json','wind-test','--study','--width','192','--spp','2')
        if ($wind.simulated_sheets -ne 1 -or $wind.timeline_frames -ne 72 -or
            $wind.metrics.resident_frames -ne ($wind.frames-1)) { throw 'Expected one simulated page in a resident scene' }
        $study = Invoke-TuligoNativeCheck @('studio', 'project.json', 'study', '--study', '--width', '256', '--spp', '2')
        if ($study.frames -ne 12 -or $study.metrics.resident_frames -ne 11 -or
            $study.sampled_frames[-1] -ne 47 -or $study.height -ne 192) {
            throw 'Unexpected preview framing or GPU reuse'
        }
        $take = Invoke-TuligoNativeCheck @('studio', 'project.json', 'take', '--width', '256', '--spp', '2')
        if ($take.frames -ne 48 -or $take.metrics.resident_frames -ne 47 -or
            $take.metrics.post_only_frames -ne 8) { throw 'Unexpected full sequence reuse' }
        foreach ($n in 0, 3, 7, 11) {
            $a = 'study/frames/{0:D6}.png' -f $n
            $b = 'take/frames/{0:D6}.png' -f $study.sampled_frames[$n]
            if ((Get-FileHash -LiteralPath $a).Hash -ne (Get-FileHash -LiteralPath $b).Hash) {
                throw "Sample $a differs from corresponding full frame $b"
            }
        }
    }
    Write-Host "Native smoke test passed. Artifacts: $work"
} finally {
    $env:Path = $previousPath
    Pop-Location
}
