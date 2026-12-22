param([Parameter(Mandatory)][string]$Source,[Parameter(Mandatory)][string]$Slang)
$ErrorActionPreference='Stop'
$out=$PSScriptRoot
Push-Location -LiteralPath $Source
try {
 $offline='renderer/shader/entry/renderer/offline_rt'
 foreach($key in @('raygen','closest_hit','any_hit','miss_sky','miss_shadow','accum','depth')){
  $file=if($key -eq 'accum'){'renderer/shader/entry/renderer/post/accum.slang'}elseif($key -eq 'depth'){"$out/depth.slang"}else{"$offline/$key.slang"}
  & $Slang -I engine/shader -I renderer/shader -matrix-layout-column-major -fvk-use-entrypoint-name -target spirv -o "$out/shaders/$key.spv" $file
  if($LASTEXITCODE -ne 0){throw "Failed compiling $key"}
 }
 python -B "$out/build_batch.py" (Get-Location).Path $Slang
 if($LASTEXITCODE -ne 0){throw 'Grouped raygen did not compile'}
 & $Slang -fvk-use-entrypoint-name -target spirv -o "$out/shaders/procedural.spv" "$out/procedural.slang"
 if($LASTEXITCODE -ne 0){throw 'Procedural material did not compile'}
 & $Slang -fp-mode precise -fvk-use-entrypoint-name -target spirv -o "$out/shaders/deform.spv" "$out/deform.slang"
 if($LASTEXITCODE -ne 0){throw 'Resident geometry compute shader did not compile'}
 & $Slang -fp-mode precise -fvk-use-entrypoint-name -target spirv -o "$out/shaders/surface.spv" "$out/surface.slang"
 if($LASTEXITCODE -ne 0){throw 'Parametric compute shader did not compile'}
 & $Slang -fvk-use-entrypoint-name -target spirv -o "$out/shaders/oidn_input.spv" "$out/oidn_input.slang"
 if($LASTEXITCODE -ne 0){throw 'OIDN input compute shader did not compile'}
}finally{Pop-Location}
