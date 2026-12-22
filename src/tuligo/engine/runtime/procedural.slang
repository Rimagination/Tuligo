// Repeatable UV-space PBR. Output is planar RGBA8 so the host can encode
// the original texels directly as portable glTF textures.
struct Material {
    uint width, height, seed, cells;
    float4 color;       // sRGB, roughness
    float variation, relief, pores, metallic;
    uint finish;
};
[[vk::push_constant]] Material params;
[[vk::binding(0,0)]] RWStructuredBuffer<uint> planes;

uint scramble(uint x)
{
    x ^= x >> 16;
    x *= 0x7feb352du;
    x ^= x >> 15;
    x *= 0x846ca68bu;
    return x ^ (x >> 16);
}
float noiseAt(int2 p, int n, uint salt)
{
    uint2 cell = uint2((p % n + n) % n);
    return float(scramble(cell.x + cell.y * uint(n) + params.seed + salt) >> 8) / 16777216.0f;
}
float field(float2 uv, int n, uint salt)
{
    float2 p = uv * float(n);
    int2 a = int2(floor(p));
    float2 t = smoothstep(0.0f,1.0f,frac(p));
    return lerp(lerp(noiseAt(a,n,salt),noiseAt(a+int2(1,0),n,salt),t.x),
                lerp(noiseAt(a+int2(0,1),n,salt),noiseAt(a+1,n,salt),t.x),t.y);
}
float2 surface(float2 uv)
{
    int c = int(params.cells);
    if (params.finish==2u || params.finish==4u) {
        // Interlaced slubs. A complete repeat contains two yarns on each axis.
        float2 q=uv*float(c);
        float yarnA=field(uv*float2(3,1),c,106u);
        float yarnB=field(uv*float2(1,3),c,117u);
        float2 st=q+float2(yarnB-.5f,yarnA-.5f)*.128f;
        float2 yarn=abs(sin(st*6.2831853f));
        float over=smoothstep(-.22f,.22f,sin(st.x*6.2831853f)*sin(st.y*6.2831853f));
        float crossed=lerp(yarn.x,yarn.y,over);
        float hue=lerp(yarnA,yarnB,over);
        float nap=field(uv,c*9,234u)-.5f;
        float dye=.086f*(field(uv,c/4+1,9u)-.5f)+.105f*(field(uv,c/2+1,134u)-.5f);
        return float2(.59f*(crossed-.65f)+.60f*(hue-.5f)+.18f*nap+dye,0.);
    }
    if (params.finish==3u || params.finish==6u) {
        if(params.finish==6u) uv=uv.yx;
        float broad=field(uv,4,313u);
        float w=uv.y+.026f*broad+.0025f*field(uv,15,514u);
        float2 grain=float2(uv.x,w);
        float fine=field(grain*float2(1,26),7,19u)-.5f;
        float bands=field(grain*float2(1,19),3,45u)-.5f;
        float ray=field(grain*float2(2,21),11,205u)-.5f;
        return float2(.48f*bands+.29f*(broad-.5f)+.43f*fine+.19f*ray,0.);
    }
    float f = field(uv,c,47u)*0.47f + field(uv,c*4,131u)*0.31f + field(uv,c*13,319u)*0.22f;
    float pores = smoothstep(.64f,.92f,field(uv,c*5,8353u))*params.pores;
    if(params.finish==1u || params.finish==5u) {
        int dots = c*4;
        float2 q = uv*float(dots);
        int2 site = int2(floor(q));
        float2 shift = float2(noiseAt(site,dots,739u),noiseAt(site,dots,89u));
        float2 delta = frac(q)-.5f-(shift-.5f)*.62f;
        float density = noiseAt(site,dots,47u);
        float pin = smoothstep(.77f,.98f,density)*(1.-smoothstep(.025f,.118f,length(delta)));
        float iron=.12f*smoothstep(.76f,.97f,field(uv,c*8,577u));
        float wash=field(uv*float2(3,1),c/3+1,95u);
        return float2(f-.52f+.34f*(wash-.5f),saturate(pores+pin+iron));
    }
    return float2(f-.5f,pores);
}
float heightAt(float2 uv)
{
    float2 s = surface(uv);
    return s.x - s.y*.53f;
}
uint packColor(float3 v)
{
    uint3 b = uint3(saturate(v)*255.0f+0.5f);
    return b.x | (b.y<<8) | (b.z<<16) | 0xff000000u;
}
[shader("compute")]
[numthreads(8,8,1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= params.width || id.y >= params.height) return;
    float2 texel = 1.0f/float2(params.width,params.height);
    float2 uv = (float2(id.xy)+.5f)*texel;
    float2 s = surface(uv);
    float2 dx = float2(texel.x,0);
    float2 dy = float2(0,texel.y);
    float2 grad = float2(heightAt(uv-dx)-heightAt(uv+dx),heightAt(uv-dy)-heightAt(uv+dy));
    float3 normal = normalize(float3(grad * params.relief / (texel * 2.0f), 1.0f));
    float3 rgb = params.color.rgb*(1.0f+params.variation*s.x-.46f*s.y);
    float roughness = params.color.a+params.variation*(.26f*s.x+.32f*s.y);
    if(params.finish==1u) {
        float oxide=smoothstep(.15f,.83f,s.y);
        float drift=field(uv*float2(3,1),6,212u);
        rgb=lerp(rgb*(.8f+.34f*drift),float3(.69,.84,.67),saturate(.16f+.28f*s.x));
        rgb=lerp(rgb,float3(.21,.12,.055),oxide);
        roughness=params.color.a+.08f*s.x+.08f*s.y;
    }
    if(params.finish==4u){
        float t=abs(frac(uv.x+.013f*s.x)-.5f);
        float band=1.-smoothstep(.087f,.095f,t);
        float stripe=1.-smoothstep(.011f,.017f,abs(t-.148f));
        rgb=lerp(rgb,rgb*float3(.35,.46,.42),band+stripe);
    }
    if(params.finish==5u) rgb*=1.-.72f*s.y;
    uint n = params.width * params.height;
    uint i = id.y*params.width+id.x;
    planes[i]=packColor(rgb);
    planes[n+i]=packColor(float3(1.0f,roughness,params.metallic));
    planes[2*n+i]=packColor(normal*.5f+.5f);
}
