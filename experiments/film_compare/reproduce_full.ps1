# Run from an installed Tuligo checkout. Every run uses a new work directory.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Work,
    [Parameter(Mandatory)][string]$Blender,
    [Parameter(Mandatory)][string]$Oidn,
    [string]$Originals = "$env:LOCALAPPDATA/Tuligo/film-dev5"
)
$ErrorActionPreference = 'Stop'
$env:OFILM = (Resolve-Path -LiteralPath $Originals).Path
$env:OIDN_LIB = (Resolve-Path -LiteralPath $Oidn).Path
$Blender = (Resolve-Path -LiteralPath $Blender).Path
$folder = (New-Item -ItemType Directory -Path $Work -ErrorAction Stop).FullName
$env:FBC = (New-Item -ItemType Directory -Path "$folder/bench").FullName
$env:HIGH = "$folder/reference"
$env:PREPARED = $env:FBC
$env:PYTHONIOENCODING = 'utf-8'
$env:PYTHONPATH = (Resolve-Path "$PSScriptRoot/../../src").Path
$env:CUDA_MODULE_LOADING = 'LAZY'
$env:BNOISE = '0.035'
$env:BEXPOSURE = '0'
$env:ITEMS = $null
$env:WATERFRAME = python -c "from tuligo.engine.forge import executable; print(executable()[0])"
if ($LASTEXITCODE) { throw 'Cannot build the release renderer' }

function Invoke-FilmTrial {
    param([string]$Program, [string[]]$Arguments)
    & $Program @Arguments
    if ($LASTEXITCODE) { throw "$Program failed with $LASTEXITCODE" }
}

Invoke-FilmTrial python @("$PSScriptRoot/native.py",'setup','0')
Invoke-FilmTrial python @("$PSScriptRoot/build_trials.py",'8')
$start = @('-b','--factory-startup','--python-exit-code','1','-P')
Invoke-FilmTrial $Blender ($start + @("$PSScriptRoot/geometry.py",'--','geometry7','7'))
Invoke-FilmTrial $Blender ($start + @("$PSScriptRoot/full_model.py",'--','product','4','planter','sofa'))
Invoke-FilmTrial python @("$PSScriptRoot/audit_models.py")
Invoke-FilmTrial $Blender ($start + @("$PSScriptRoot/cycles.py",'--','fresh','3','planter','sofa'))
Invoke-FilmTrial $Blender ($start + @("$PSScriptRoot/cycles.py",'--','evidence','1','planter','sofa'))
foreach ($variant in @('original','shared')) {
    $env:VARIANTS = $variant
    $env:SUFFIX = if ($variant -eq 'shared') { 'Film' } else { '' }
    Invoke-FilmTrial python @("$PSScriptRoot/full_stills.py",'0','1','2','-1')
}
Invoke-FilmTrial python @("$PSScriptRoot/open_study.py",'reference','--projects',$env:PREPARED,
    '--exe',$env:WATERFRAME,'--out',$env:HIGH)
Invoke-FilmTrial python @("$PSScriptRoot/audit_stills.py")
foreach ($item in @('planter','sofa')) {
    $plan = if ($item -eq 'planter') { "$env:OFILM/planter/task.json" } else { "$env:OFILM/sofa/r5-task.json" }
    $result = tuligo pipeline $plan "$folder/pipe-final-$item" --gpu-mesh --verify --sobol --adaptive-min 128 --oidn-shared $env:OIDN_LIB --json
    $code = $LASTEXITCODE
    $data = $result | ConvertFrom-Json
    if ($code -notin @(0,2) -or !$data.result.build.verified -or $data.result.blockers.Count -or $data.result.delivery_allowed) {
        throw "Production verification failed for $item. $result"
    }
}
Invoke-FilmTrial python @("$PSScriptRoot/summarize_full.py","$folder/report/results.json")
