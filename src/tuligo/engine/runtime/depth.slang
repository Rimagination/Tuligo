// Auxiliary depth only, same pinhole transform as the TruvisRenderer offline camera.
#include "lib/renderer/offline_rt/payload.slangi"
#include "lib/renderer/ray_numeric.slangi"
[shader("raygeneration")]
void depth_guide(){
 uint2 tid=DispatchRaysIndex().xy;
 float2 uv=(float2(tid)+0.5)/float2(DispatchRaysDimensions().xy);
 float4 target=mul(engine::binding::per_frame_data.inv_projection,float4(uv.x*2-1,1-uv.y*2,1,1));
 RayDesc r;
 r.Origin=engine::binding::per_frame_data.camera_pos;
 r.Direction=mul(engine::binding::per_frame_data.inv_view,float4(normalize(target.xyz),0)).xyz;
 r.TMin=RT_PRIMARY_T_MIN; r.TMax=RT_TRACE_T_MAX;
 RtTracePayload h=RtTracePayload::make(123);
 TraceRay(renderer::render_passes::offline_rt::rt_tlas,RAY_FLAG_NONE,255,0,0,0,r,h);
 renderer::render_passes::offline_rt::rt_single_frame_output.Store(tid,float4(h.surface.hit_t,0,0,1));
}
