param([Parameter(Mandatory)][string]$OutputDir)
$ErrorActionPreference = 'Stop'
$template = Join-Path $PSScriptRoot '../../../../examples/human/portrait/viewer.html'
$page = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $template).Path)
$start = $page.IndexOf('<div id="stills">')
$end = $page.IndexOf('<h2>实时模型</h2>')
if ($start -lt 0 -or $end -le $start) { throw "Cannot locate the portrait controls" }
$buttons = @'
<div id="stills">
<div class="row"><button data-file="Yan10" aria-pressed="true">沈砚 · 10°</button><button data-file="before">原版正面</button></div>
<div class="row"><button data-file="slim">偏窄</button><button data-file="Yan0">拟合正面</button><button data-file="broad">偏方</button></div>
<div class="row"><button data-file="Yan-32">−32°</button><button data-file="Yan48">48°</button><button data-file="clay65">素模 65°</button></div>
<div class="row"><button data-file="left0">左侧主光</button><button data-file="right0">右侧主光</button></div>
</div>
'@
foreach ($match in [regex]::Matches($buttons,'data-file="([^"]+)"')) {
    $file = Join-Path $OutputDir ($match.Groups[1].Value + '.png')
    if (!(Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing render $file" }
}
$page = $page.Substring(0,$start) + $buttons + $page.Substring($end)
$page = $page.Replace('新版 · 10°','拟合版 · 10°').Replace('实时模型</h2>','拟合版实时模型</h2>')
$page = $page.Replace('</aside>', '<p><a href="slim.glb" download>偏窄版</a>　<a href="broad.glb" download>偏方版</a>　<a href="gnm.obj" download>拟合原网格</a></p></aside>')
$bytes = [IO.File]::ReadAllBytes((Join-Path $OutputDir 'Yan.glb'))
$page = $page.Replace('__GLB__',[Convert]::ToBase64String($bytes))
[IO.File]::WriteAllText((Join-Path $OutputDir 'view.html'),$page,[Text.UTF8Encoding]::new($false))
