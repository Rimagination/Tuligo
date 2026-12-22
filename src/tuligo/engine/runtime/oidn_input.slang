// R32G32B32A32 ray guides -> linear RT filter input. Do not round-trip
// colour or guides through the host. Retain a small adaptive histogram.
struct Pack {
    float4* data;
    uint* counts;
    uint pixels;
    uint spp;
    uint width;
};
[[vk::push_constant]] ConstantBuffer<Pack> pc;
// Truncated Gaussian reconstruction adapted from pbrt-v4 filters.h,
// Copyright (c) 1998-2020 Matt Pharr, Wenzel Jakob, and Greg Humphreys.
// Apache-2.0, see src/integrations/pbrt.LICENSE. Evaluate the separable
// kernel on a 3x3 footprint in linear light, respecting strong discontinuities.
void reconstruct(uint i){
    uint w=pc.width;
    int2 loc=int2(i%w,i/w);
    int2 last=int2(w-1,pc.pixels/w-1);
    float3 center=pc.data[3*pc.pixels+i].xyz;
    const float k=(exp(-2.0)-exp(-4.5))/(1.0-exp(-4.5));  // sigma .5, radius 1.5
    float3 sum=center;
    float weight=1.0;
    [unroll] for(int y=-1;y<=1;y++){
        [unroll] for(int x=-1;x<=1;x++){
            if(x==0&&y==0)continue;
            int2 q=clamp(loc+int2(x,y),int2(0),last);
            float3 s=pc.data[3*pc.pixels+uint(q.y)*w+uint(q.x)].xyz;
            float3 delta=s-center;
            float threshold=0.06+0.32*length(center);
            if(dot(delta,delta)>threshold*threshold)continue;
            float v=(x==0||y==0)?k:k*k;
            sum+=v*s;weight+=v;
        }
    }
    float3 rgb=sum/weight;
    pc.counts[3*i]=asuint(rgb.x);
    pc.counts[3*i+1]=asuint(rgb.y);
    pc.counts[3*i+2]=asuint(rgb.z);
}
[shader("compute")]
[numthreads(128,1,1)]
void main(uint3 tid:SV_DispatchThreadID){
    uint i=tid.x+tid.y*65536u;
    if(i>=pc.pixels)return;
    if(pc.spp==0xffffffffu){reconstruct(i);return;}
    uint a=pc.pixels+i;
    uint n=pc.pixels*2+i;
    float4 c=pc.data[i];
    if(pc.spp>0){
        uint samples=c.w<0 ? min(uint(-c.w),pc.spp) : pc.spp;
        InterlockedAdd(pc.counts[samples],1u);
    }
    pc.data[i]=float4(clamp(c.xyz,0.0,70.0),1.0);
    pc.data[a]=float4(saturate(pc.data[a].xyz),1.0);
    float3 v=pc.data[n].xyz;
    float3 normal=v*2.0-1.0;
    pc.data[n]=float4((all(v==0.0)||dot(normal,normal)==0.0) ? float3(0.0) : normalize(normal),1.0);
}
