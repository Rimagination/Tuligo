param([Parameter(Mandatory)][string]$OutputDir)
$ErrorActionPreference = 'Stop'
$template = Join-Path $PSScriptRoot '../../../../../../examples/human/portrait/viewer.html'
$page = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $template).Path)
$buttons = @'
<div id="stills">
<div class="row"><button data-file="Lumi" aria-pressed="true">肖像 12°</button><button data-file="Front">正面</button></div>
<div class="row"><button data-file="Angle">转面 40°</button><button data-file="Profile">侧面 85°</button><button data-file="Sculpt">素模</button></div>
</div>
'@
foreach ($image in @('Lumi','Front','Angle','Profile','Sculpt')) {
    if (!(Test-Path -LiteralPath (Join-Path $OutputDir "$image.png") -PathType Leaf)) { throw "Missing $image.png" }
}
$camera = @'
<canvas id="gl" data-camera='{"offset":-90,"center":[0,-0.014,0.012],"detail":[0,0.002,0.084],"width":8.2,"height":6.62,"dragFromStill":true}' data-clay="^(Face|Sclera|Lip|Lid|Lash|Nose|Mouth|Brow|Neck|Ear_|EarInner|EarFold)"
'@
$start = $page.IndexOf('<div id="stills">')
$end = $page.IndexOf('<h2>实时模型</h2>')
if ($start -lt 0 -or $end -le $start) { throw 'Missing viewer controls' }
$page = $page.Substring(0,$start) + $buttons + $page.Substring($end)
$page = $page.Replace('<canvas id="gl"', $camera).Replace('沈砚','露弥').Replace('Yan10.png','Lumi.png')
$page = $page.Replace('新版 · 10°','露弥　/　12°').Replace('Yan.glb','Lumi.glb').Replace('clay.glb','Clay.glb')
$page = $page.Replace('#91a2ae,#445361 57%,#25313a','#5d9fa8,#245369 57%,#152138').Replace('拖动模型旋转','点「材质」或拖动图片旋转')
$bytes = [IO.File]::ReadAllBytes((Join-Path $OutputDir 'Lumi.glb'))
$page = $page.Replace('__GLB__',[Convert]::ToBase64String($bytes))
[IO.File]::WriteAllText((Join-Path $OutputDir 'view.html'),$page,[Text.UTF8Encoding]::new($false))
