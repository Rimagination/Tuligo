"""Build the grouped entry from unmodified upstream sources in a temporary overlay."""
from pathlib import Path
import hashlib
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent


def build(repo: Path, compiler: str, *, adaptive=False, tracked=False, skin=False, reference=False):
    shader = repo / 'renderer/shader'

    def pinned(name, expected):
        source = (shader/name).read_text('utf8')
        if hashlib.sha256(source.encode()).hexdigest() != expected:
            raise ValueError(f'Upstream {name} changed. Review the trace and accumulation ABI before rebuilding.')
        return source

    ray = pinned('entry/renderer/offline_rt/raygen.slang',
                 'ca9874ea377c3fd1929afec6b782f9dabe46d306b33e7042366f8c483c4bfc3e')
    pinned('entry/renderer/post/accum.slang',
           '5581da52b9af7daea1feb1690c6b0dcd644b0c86d966923356607a498d22236e')
    header = 'abi/renderer/render_passes/offline_rt/mod.slangi'
    abi = pinned(header, '3245bdb245a50595d743d346d4c615feb3c989800e76a532ce28c972167259bd')
    if skin:
        assert not tracked
        hook = 'const RtDirectLightingSample direct_lighting ='
        assert ray.count(hook) == 1
        ray = ray.replace('static RayDesc offline_camera_ray', (HERE/'subsurface.slangi').read_text('utf8')
                          + '\nstatic RayDesc offline_camera_ray')
        ray = ray.replace(hook, 'if (!tuligo_walk(surface, payload, ray.Direction, path)) break;\n        '+hook)
    if reference:
        assert skin and not adaptive
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            unit=Path(tmp)/'skin.slang'
            unit.write_text(ray,encoding='utf8')
            subprocess.run([compiler,'-I','engine/shader','-I','renderer/shader','-matrix-layout-column-major',
                            '-fvk-use-entrypoint-name','-target','spirv','-o',str(unit.with_suffix('.spv')),
                            str(unit)],cwd=repo,check=True)
            unit.with_suffix('.spv').replace(HERE/'shaders/raygen_skin.spv')
        return

    # Keep the first 32 bytes compatible with hit, miss and depth shaders.
    abi = abi.replace('float2 sample_jitter_px;', 'float2 sample_jitter_px; float2 extra[3];')
    if adaptive:
        abi = abi.replace('float2 extra[3];', 'float2 extra[3]; uint min_samples; float relative_error;')
    ray = ray.replace('offline_camera_ray(uint2 thread_id)', 'offline_camera_ray(uint2 thread_id, float2 jitter)')
    ray = ray.replace('push_const.sample_jitter_px', 'jitter')
    ray = ray.replace('[shader("raygeneration")]\nvoid main_ray_gen()', 'static float4 trace_one(uint index, float2 jitter)')
    ray = ray.replace('offline_camera_ray(thread_id)', 'offline_camera_ray(thread_id,jitter)')
    ray = ray.replace('push_const.spp_idx', 'index')
    ray = ray[:ray.index('// raygen 只写')] + 'return float4(output_radiance,1.0f);\n}\n'
    ray += (HERE/('adaptive.slangi' if adaptive else 'batch.slangi')).read_text('utf8')
    if tracked:
        # Only opaque PBR factors may reuse paths. Every primary and indirect
        # hit participates, not just the visible front surface.
        abi = abi.replace('float2 extra[3];', 'float2 extra[3]; uint changed;')
        if adaptive:
            abi = abi.replace('uint changed; uint min_samples; float relative_error;',
                              'uint min_samples; float relative_error; uint changed;')
        hit = 'RtSurfaceHit surface = payload.surface;'
        assert ray.count(hit) == 1
        ray = ray.replace(hit, hit + '\n        if (payload.hit) touched |= 1u << (surface.instance_id % 31u);')
        ray = ray.replace('trace_one(uint index, float2 jitter)', 'trace_one(uint index, float2 jitter, inout uint touched)')
        ray = ray.replace('trace_one(index, jitter)', 'trace_one(index, jitter, touched)')
        ray = ray.replace('trace_one(sample_index, dj)', 'trace_one(sample_index, dj, touched)')
        hook = '[shader("raygeneration")]\nvoid main_ray_gen()\n{'
        assert ray.count(hook) == 1
        ray = '[[vk::binding(2, 3)]] RWStructuredBuffer<uint> paths;\n' + ray.replace(
            hook, hook + '\n' + (HERE/'paths.slangi').read_text('utf8'))
        ray = ray[:ray.rindex('}')] + '    if (beauty) paths[address] = touched | 0x80000000u;\n}\n'

    with tempfile.TemporaryDirectory(dir=HERE) as tmp:
        overlay = Path(tmp)
        (overlay/header).parent.mkdir(parents=True)
        (overlay/header).write_text(abi, 'utf8')
        (overlay/'raygen.slang').write_text(ray, 'utf8')
        spv = overlay/('raygen_adaptive.spv' if adaptive else 'raygen_batch.spv')
        if tracked:
            spv = spv.with_stem(spv.stem + '_tracked')
        if skin:
            spv = spv.with_stem(spv.stem + '_skin')
        subprocess.run([compiler, '-I', str(overlay), '-I', 'engine/shader', '-I', 'renderer/shader',
                        '-matrix-layout-column-major', '-fvk-use-entrypoint-name', '-target', 'spirv',
                        '-o', str(spv), str(overlay/'raygen.slang')], cwd=repo, check=True)
        spv.replace(HERE/'shaders'/spv.name)


if __name__ == '__main__':
    if '--tracked-only' not in sys.argv:
        for mode in (['adaptive'] if '--adaptive-only' in sys.argv else ['batch','adaptive','reference']):
            build(Path(sys.argv[1]).resolve(),sys.argv[2],skin=True,adaptive=mode=='adaptive',
                  reference=mode=='reference')
    for adaptive in ([] if '--skin-only' in sys.argv else [True] if '--adaptive-only' in sys.argv else [False, True]):
        for tracked in ([True] if '--tracked-only' in sys.argv else [False, True]):
            build(Path(sys.argv[1]).resolve(), sys.argv[2], adaptive=adaptive, tracked=tracked)
