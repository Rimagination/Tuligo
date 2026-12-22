// Construct parametric surfaces directly in a storage buffer, as in Bevy's
// compute_mesh pattern. Layout is local position, normal, tangent, UV then u32 faces.
struct Grid {
    float* src;
    float* outV;
    uint* outI;
    uint n;
    uint rows;
    uint kind;
    uint vertices;
};
[[vk::push_constant]] ConstantBuffer<Grid> g;
float3 read3(uint b) {return float3(g.src[b],g.src[b+1],g.src[b+2]);}
void write3(uint o,float3 v){g.outV[o]=v.x;g.outV[o+1]=v.y;g.outV[o+2]=v.z;}
// Round the same intermediates as the f32 reference implementation.
float3 product(float3 a,float3 b){return float3(double3(a)*double3(b));}
float ratio(float a,float b){return float(double(a)/double(b));}
float3 unit(float3 a){
    precise float3 sq=product(a,a);
    precise float len=float(sqrt(double((sq.x+sq.y)+sq.z)));
    return product(a,ratio(1.0,len).xxx);
}
float3 perpendicular(float3 a,float3 b){
    return product(a.yzx,b.zxy)-product(a.zxy,b.yzx);
}
float3 turned(uint i,uint j){
    uint b=(j*g.n+i)*6;
    float r=g.src[b];
    return float3(float(double(r)*double(g.src[b+1]))+g.src[b+4],
                  float(double(r)*double(g.src[b+2]))+g.src[b+5],g.src[b+3]);
}
void triangle(uint idx,uint a,uint b,uint c){
    g.outI[idx]=a;g.outI[idx+1]=b;g.outI[idx+2]=c;
}
[shader("compute")]
[numthreads(128,1,1)]
void main(uint3 tid:SV_DispatchThreadID){
    uint h=tid.x;
    if(h>=g.vertices)return;
    uint n=g.n, cols=n+1, m=g.rows-1;
    uint group=h/(cols*g.rows), row=(h/cols)%g.rows, x=h%cols, i=x%n;
    float3 v,N,T;
    float u=ratio(float(x),float(n)),w;
    bool band=row>0;
    uint dest=0;
    if(g.kind==0){
        uint j=row%m;
        v=turned(i,j);
        T=unit(turned((i+1)%n,j)-turned((i+n-1)%n,j));
        float3 y=unit(turned(i,(j+1)%m)-v)+unit(v-turned(i,(j+m-1)%m));
        N=unit(perpendicular(T,y));
        w=g.src[n*m*6+row];
        if(band)dest=((row-1)*n+x)*6;
    }else if(g.kind==1){
        // Two duplicate chart rows preserve UV discontinuities at the welts.
        uint j=row-uint(row>=23)-uint(row>=44);
        uint b=2+6*(j*n+i);
        v=read3(b);
        T=unit(read3(b+3));
        float3 grad=read3(b+(j<64?6*n:0))-read3(b-(j>0?6*n:0));
        N=unit(perpendicular(T,grad));
        float tile=g.src[0];
        if(row<23 || row>=44){
            u=ratio(v.x,tile); w=ratio(v.y,tile)*(j<32?-1.0:1.0);
            T=unit(float3(1,0,0)-product(N,N.xxx));
        }else{
            u=ratio(float(double(u)*double(g.src[1])),tile); w=ratio(v.z,tile);
        }
        band=band && row!=23 && row!=44;
        if(band)dest=((j-1)*n+x)*6;
    }else{
        uint b=1+cols*3+7*(group*g.rows+row);
        float3 dir=read3(b+3);
        float3 sc=read3(1+x*3);
        // A rotated seam may expose the sign of a zero-valued component.
        float zsin=asfloat(asuint(sc.x)&0x80000000u);
        float zcos=asfloat(asuint(sc.y)&0x80000000u);
        N=product(dir,sc.yyy)-float3(zsin,zsin,sc.x);
        T=product(-dir,sc.xxx)-float3(zcos,zcos,sc.y);
        v=read3(b)+product(N,g.src[0].xxx);
        u=sc.z;w=g.src[b+6];
        uint size=m*n*6;
        uint base=group*(size+6*(n-2));
        if(band)dest=base+((row-1)*n+x)*6;
        if(g.kind==3 && (row==0||row==m) && x>0 && x<n-1){
            uint a=h-x;
            uint cap=base+size+3*(x-1);
            if(row==0)triangle(cap,a,a+x+1,a+x);
            else triangle(cap+3*(n-2),a,a+x,a+x+1);
        }
    }
    uint o=h*11;
    write3(o,v);write3(o+3,N);write3(o+6,T);g.outV[o+9]=u;g.outV[o+10]=w;
    if(band && x<n){
        uint a=h-cols;
        triangle(dest,a,a+1,h+1);
        triangle(dest+3,a,h+1,h);
    }
}
