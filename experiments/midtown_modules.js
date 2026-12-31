// Camera-local instancing for the optional Midtown viewer. Distances in metres.
// One unit mesh per detail type. X/Y are fractions of the bay, Z points outside.
import {functions as kitFunctions} from './midtown-kit.js';
const C=globalThis.Cesium;
const NEAR=80, MID=300, RECORD=16;
const atlas=[0,0,0,1], stone=[.82,.76,.66,0], sand=[.67,.55,.42,0],
      iron=[.20,.21,.22,0], bronze=[.30,.245,.195,0], silver=[.57,.61,.63,0],
      slate=[.20,.23,.26,0], gold=[.73,.55,.34,0], fabric=[.135,.155,.176,0];

function template(build) {
  const vertices=[];
  function quad(a,b,c,d,normal,finish){
    for(const p of [a,b,c,a,c,d]){
      vertices.push(...p,...normal,...finish,p[0]-a[0],c[0]-p[0],p[1]-a[1],c[1]-p[1]);
    }
  }
  function box(x,X,y,Y,z,Z,f,side=f){
    const a=[x,y,Z], b=[X,y,Z], c=[X,Y,Z], d=[x,Y,Z],
          e=[x,y,z], g=[X,y,z], h=[X,Y,z], k=[x,Y,z];
    quad(a,b,c,d,[0,0,1],f);
    quad(e,a,d,k,[-1,0,0],side);
    quad(b,g,h,c,[1,0,0],side);
    quad(d,c,h,k,[0,1,0],side);
    quad(e,g,b,a,[0,-1,0],side);
  }
  build(box);
  return new Float32Array(vertices);
}

// The original textured glass stays behind a continuous raised wall skin.
// A hole through the skin exposes the original glazing at the back of each reveal.
function masonry(l,r,b,t,depth,trim,brick=false) {
  return template(box=>{
    box(0,l,0,1,0,depth,atlas,trim);
    box(r,1,0,1,0,depth,atlas,trim);
    box(l,r,0,b,0,depth,atlas,trim);
    box(l,r,t,1,0,depth,atlas,trim);
    const w=brick?.022:.032;
    box(l,l+w,b,t,.002,.063,iron);
    box(r-w,r,b,t,.002,.063,iron);
    box(l+w,r-w,b,b+.022,.002,.063,iron);
    box(l+w,r-w,t-.022,t,.002,.063,iron);
    box(l-.048,r+.048,b-.036,b+.004,depth-.01,depth+.105,trim);
    box(l-.036,r+.036,t,t+.036,depth-.01,depth+.056,trim);
    if(!brick) {
      box(l-.057,r+.057,t+.035,t+.055,depth-.01,depth+.112,trim);
      box(l-.036,l,b,t,depth-.01,depth+.047,trim);
      box(r,r+.036,b,t,depth-.01,depth+.047,trim);
    }
  });
}

function curtain(metal,ribbon=false) {
  return template(box=>{
    box(0,.026,0,1,0,.135,metal);
    box(.974,1,0,1,0,.135,metal);
    const y=ribbon?.176:.121;
    box(.026,.974,y-.009,y+.009,0,.088,metal);
    box(.026,.974,1-y-.009,1-y+.009,0,.083,metal);
    if(ribbon) box(.487,.513,y+.017,1-y-.017,0,.085,silver);
    else box(.026,.974,0,.012,0,.145,metal);
  });
}
function cornice(color) {
  return template(box=>{
    box(0,1,0,.46,0,.26,color);
    box(0,1,.46,.54,0,.31,bronze);
    box(0,1,.54,.85,0,.41,color);
    box(0,1,.85,1,0,.52,color);
  });
}
function frontage(color,trim,awning) {
  return template(box=>{
    box(0,1,.916,.978,0,.31,color);
    box(0,1,.967,.975,.308,.332,trim);
    box(0,1,.978,1,0,.43,trim);
    box(0,1,.865,.916,0,.23,trim);
    if(awning) {
      box(0,1,.755,.802,0,.95,fabric);
      box(0,1,.706,.759,.87,.96,fabric);
      box(0,1,.7,.707,.88,.96,gold);
    }
  });
}
function entrance(metal,roof) {
  return template(box=>{
    for(const x of [0,.943]){
      box(x,x+.057,0,.79,0,.335,metal);
      box(x,x+.057,0,.082,0,.38,metal);
    }
    box(-.064,1.064,.783,.818,0,1.47,roof);
    box(-.064,1.064,.818,.84,0,1.5,metal);
    box(-.065,1.065,.782,.792,1.46,1.513,gold);
    for(const x of [.094,.906]) {
      box(x,x+.009,.837,.954,1.12,1.154,metal);
      box(x,x+.009,.948,.957,0,1.154,metal);
    }
  });
}
function prototypes() {
  return {
    limestone:masonry(.232,.769,.086,.768,.178,stone),
    sandstone:masonry(.164,.838,.107,.793,.161,sand),
    brick:masonry(.212,.791,.084,.755,.139,stone,true),
    darkBrick:masonry(.192,.815,.065,.821,.148,sand,true),
    precast:masonry(.127,.873,.083,.832,.224,stone,true),
    ribbon:curtain(silver,true), glass:curtain(silver), metal:curtain(bronze),
    coping:cornice(stone), parapet:cornice(slate),
    belt:template(box=>box(0,1,0,1,0,.278,stone)),
    rail:template(box=>box(0,1,0,1,0,.182,iron)),
    base:frontage(stone,sand,false), shop:frontage(iron,bronze,true),
    lobby:frontage(silver,slate,false), cafe:frontage(bronze,iron,true),
    portal:entrance(bronze,iron), canopy:entrance(silver,slate),
    pillar:template(box=>box(0,1,0,1,0,.225,stone)),
    post:template(box=>box(0,1,0,1,0,.149,iron))
  };
}

const vertex=`
in vec3 a_pos;
in vec3 a_normal;
in vec4 a_paint;
in vec4 i_origin;
in vec4 i_axis;
in vec4 i_grid;
in vec4 i_tint;
in vec4 a_edges;
out vec4 v_edges;
out vec2 v_face;
out vec3 v_point;
out vec3 v_normal;
out vec4 v_paint;
out vec3 v_uv;
out vec3 v_tint;
void main(){
  vec3 right=vec3(i_axis.xy,0.);
  vec3 outwards=vec3(i_axis.y,-i_axis.x,0.);
  mat3 basis=mat3(right,vec3(0.,0.,1.),outwards);
  v_point=i_origin.xyz+basis*(a_pos*vec3(i_origin.w,i_axis.z,i_grid.z));
  v_normal=basis*a_normal;
  v_paint=a_paint;
  v_edges=a_edges*i_origin.wwww;
  v_edges.zw=a_edges.zw*i_axis.zz;
  v_face=vec2(a_pos.z,abs(a_normal.z));
  v_uv=vec3((i_grid.xy+vec2(a_pos.x,1.-a_pos.y))*.125,i_axis.w);
  v_tint=i_tint.rgb*mix(i_tint.a,i_grid.w,a_pos.y);
  gl_Position=czm_modelViewProjection*vec4(v_point,1.);
  czm_vertexLogDepth();
}`;

const fragment=`
uniform sampler2D u_masonry;
uniform sampler2D u_towers;
uniform sampler2D u_lobby;
uniform sampler2D u_depth;
uniform sampler2D u_stone;
in vec2 v_face;
in vec4 v_edges;
in vec3 v_point;
in vec3 v_normal;
in vec4 v_paint;
in vec3 v_uv;
in vec3 v_tint;
${kitFunctions}
void main(){
  vec3 n=normalize(v_normal);
  vec3 sunlight=normalize(vec3(.48,.64,1.30));
  vec2 xy=(v_point.xy-vec2(.48,.64)*v_point.z/1.3)/2048.+.5;
  vec2 packedZ=texture(u_depth,xy).rg;
  float z=dot(packedZ,vec2(256.,1.))*255./16.-64.;
  float occ=smoothstep(2.,6.,z-v_point.z);
  vec3 srgb=v_paint.rgb;
  if(v_paint.a>.5) {
    srgb=kitSurface(v_uv.z,v_uv.xy);
  }else{
    // Weathering on stone, brighter outward edges on anodized metal.
    vec2 coord=vec2(dot(v_point.xy,vec2(n.y,-n.x)),v_point.z);
    float mineral=texture(u_stone,coord/3.9).g;
    bool masonry=v_uv.z<5.5 || v_uv.z==9.;
    srgb*=masonry?.78+.40*mineral:.94+.11*mineral;
    srgb*=mix(.65+.34*smoothstep(0.,.20,v_face.x),1.,v_face.y);
    if(v_face.y>.9) {
      float bevel=masonry?.026:.012;
      float lip=1.-smoothstep(0.,bevel,min(v_edges.y,v_edges.w));
      float foot=1.-smoothstep(0.,bevel,min(v_edges.x,v_edges.z));
      srgb=srgb*(1.-.32*foot)+vec3(.16,.155,.14)*lip;
    }
    if(!masonry)srgb*=.80+.35*max(n.z,0.);
  }
  vec3 light=vec3(.27,.31,.36)*(.91+.4*n.z)+
             vec3(1.01,.95,.84)*max(0.,dot(n,sunlight))*(1.-.78*occ);
  out_FragColor=vec4(pow(srgb,vec3(2.2))*v_tint*light,1.);
  czm_writeLogDepth();
}`;

// Each template has one interleaved instance buffer, resized only on demand.
class Batch {
  constructor(geometry) {
    this.geometry=geometry;
    this.data=new Float32Array(64*RECORD);
    this.count=0;
  }
  put(x,y,z,w,ux,uy,h,id,u,v,scale,lo,hi,wall){
    const i=this.count++*RECORD;
    if(i===this.data.length){
      const data=new Float32Array(i*2);
      data.set(this.data);
      this.data=data;
    }
    const a=this.data;
    a[i]=x;a[i+1]=y;a[i+2]=z;a[i+3]=w;
    a[i+4]=ux;a[i+5]=uy;a[i+6]=h;a[i+7]=id;
    a[i+8]=u;a[i+9]=v;a[i+10]=scale;a[i+11]=hi;
    a[i+12]=wall[12];a[i+13]=wall[13];a[i+14]=wall[14];a[i+15]=lo;
  }
  upload(context,common){
    if(!this.count)return;
    if(!this.buffer || this.buffer.sizeInBytes<this.data.byteLength){
      this.command?.vertexArray.destroy();
      const shape=C.Buffer.createVertexBuffer({context,typedArray:this.geometry,usage:C.BufferUsage.STATIC_DRAW});
      this.buffer=C.Buffer.createVertexBuffer({context,sizeInBytes:this.data.byteLength,usage:C.BufferUsage.DYNAMIC_DRAW});
      const attr=(index,componentsPerAttribute,offset)=>({
        index,componentsPerAttribute,vertexBuffer:index<3 || index===7?shape:this.buffer,
        componentDatatype:C.ComponentDatatype.FLOAT,offsetInBytes:4*offset,
        strideInBytes:index<3 || index===7?56:RECORD*4,instanceDivisor:index<3 || index===7?0:1
      });
      const vertexArray=new C.VertexArray({context,attributes:[
        attr(0,3,0),attr(1,3,3),attr(2,4,6),attr(3,4,0),attr(4,4,4),attr(5,4,8),attr(6,4,12),attr(7,4,10)]});
      this.command=new C.DrawCommand({...common,vertexArray,count:this.geometry.length/14});
    }
    this.buffer.copyFromArrayView(this.data.subarray(0,this.count*RECORD));
    this.command.instanceCount=this.count;
  }
}

const types=['','limestone','sandstone','brick','darkBrick','precast','ribbon','glass','metal',
             'base','shop','lobby','cafe'];
const clamp=(x,l,h)=>Math.max(l,Math.min(h,x));
function cellIndex(bytes){
  const [magic,count,stride,size]=new Uint32Array(bytes,0,4);
  if(magic!==0x31444f4d || stride!==RECORD || bytes.byteLength!==16+count*stride*4)
    throw Error('Bad Midtown module header');
  const groups=new Map();
  for(let i=0;i<count;i++){
    const w=new Float32Array(bytes,16+i*stride*4,stride);
    const x=Math.floor((w[0]+.5*w[3]*w[4])/size), y=Math.floor((w[1]+.5*w[3]*w[5])/size);
    const key=x+','+y;
    if(!groups.has(key))groups.set(key,{x:(x+.5)*size,y:(y+.5)*size,r:0,walls:[]});
    const group=groups.get(key);
    group.walls.push(w);
    group.r=Math.max(group.r,size*.71+w[3]*.5);
  }
  return [...groups.values()];
}

function emitWall(w,eye,dir,batches,planes) {
  const [x,y,z,width,ux,uy,height,id,gridX,gridY,cols,rows]=w;
  const dx=eye.x-x,dy=eye.y-y,dz=eye.z-z;
  const normal=dx*uy-dy*ux,along=dx*ux+dy*uy;
  if(normal<=.02 || normal>=MID || width<.85)return;
  const outside=along-clamp(along,0,width);
  const horizontal=normal*normal+outside*outside;
  const vertical=dz-clamp(dz,0,height);
  if(horizontal+vertical*vertical>=MID*MID)return;
  const forward=-dx*dir.x-dy*dir.y-dz*dir.z;
  const facing=ux*dir.x+uy*dir.y;
  if(forward+Math.max(0,width*facing)+Math.max(0,height*dir.z)<-2)return;
  for(const p of planes){
    if(-dx*p.x-dy*p.y-dz*p.z+Math.max(0,width*(ux*p.x+uy*p.y))+Math.max(0,height*p.z)<-3)return;
  }
  const street=id>=9;
  const modern=id>=6 && !street;
  const exposure=t=>w[15]+(1-w[15])*clamp(t/height,0,1);
  function part(type,left,base,length,h){
    const gap=along-clamp(along,left,left+length),v=dz-clamp(dz,base,base+h);
    const d=Math.sqrt(normal*normal+gap*gap+v*v);
    if(d>=MID)return;
    for(const p of planes){
      if((ux*left-dx)*p.x+(uy*left-dy)*p.y+(base-dz)*p.z+
         Math.max(0,length*(ux*p.x+uy*p.y))+Math.max(0,h*p.z)<-3)return;
    }
    batches[type].put(x+ux*left,y+uy*left,z+base,length,ux,uy,h,id,0,0,
                       clamp((MID-d)/40,.08,1),exposure(base),exposure(base+h),w);
  }
  if(street) {
    part(types[id],0,0,width,height);
    const metal=id===10 || id===11;
    const jamb=clamp(width*.024,.105,.39);
    part(metal?'post':'pillar',0,0,jamb,height*.88);
    part(metal?'post':'pillar',width-jamb,0,jamb,height*.88);
    if((id===9 || id===11) && width>4.2){
      const span=clamp(.247*width/cols,2.2,Math.min(5.6,width*.9));
      part(metal?'canopy':'portal',(width-span)*.5,0,span,height);
    }
    return;
  }
  const cw=width/cols, ch=height/rows;
  const cap=modern?.32:.52;
  if(width>1.25)part(modern?'parapet':'coping',0,height-cap,width,cap);
  const interval=modern?6:4;
  if(width>1.6 && ch>2.2) {
    for(let i=interval;i<rows;i+=interval){
      const base=ch*i;
      if(Math.abs(base-dz)<MID)part(modern?'rail':'belt',0,base-.045,width,modern?.09:.15);
    }
  }
  if(horizontal+vertical*vertical>=NEAR*NEAR || cw<.87 || ch<1.85)return;
  const batch=batches[types[id]];
  const minRow=Math.max(0,Math.floor((dz-NEAR)/ch)), maxRow=Math.min(rows,Math.ceil((dz+NEAR)/ch));
  for(let j=minRow;j<maxRow;j++){
    const z0=j*ch, off=z0+.5*ch-dz;
    const r2=NEAR*NEAR-off*off-normal*normal;
    if(r2<=0)continue;
    const r=Math.sqrt(r2),lo=exposure(z0),hi=exposure(z0+ch);
    let first=Math.max(0,Math.ceil((along-r)/cw-.5)),last=Math.min(cols-1,Math.floor((along+r)/cw-.5));
    // Clip the whole row to the frustum before emitting window instances.
    for(const p of planes){
      const s=(ux*p.x+uy*p.y)*cw;
      const margin=1.5-dx*p.x-dy*p.y+(z0-dz)*p.z+Math.max(0,ch*p.z);
      if(s>.0001)first=Math.max(first,Math.floor(-margin/s));
      else if(s<-.0001)last=Math.min(last,Math.ceil(-margin/s));
      else if(margin<0)last=-1;
    }
    for(let i=first;i<=last;i++){
      const t=i*cw;
      if(forward+facing*(t+.5*cw)+dir.z*(z0+.5*ch)<-4)continue;
      const delta=t+.5*cw-along;
      const distance=Math.sqrt(normal*normal+delta*delta+off*off);
      batch.put(x+ux*t,y+uy*t,z+z0,cw,ux,uy,ch,id,gridX+i,gridY+rows-1-j,
                clamp((NEAR-distance)/14,.10,1),lo,hi,w);
    }
  }
}

class Facades {
  constructor(groups,anchor,shader){
    this.groups=groups;
    this.inverse=C.Matrix4.inverseTransformation(anchor,new C.Matrix4());
    this.anchor=anchor;
    this.shader=shader;
    this.batches=Object.fromEntries(Object.entries(prototypes()).map(([k,v])=>[k,new Batch(v)]));
    this.eye=new C.Cartesian3(0,0,1e6);
    this.direction=new C.Cartesian3();
    this.stats={};
  }
  update(frame) {
    if(!frame.passes.render || !['u_masonry','u_towers','u_lobby','u_depth'].every(k=>this.shader.uniformMap[k]()?.width>1))return;
    const {context,camera}=frame;
    if(!this.common) {
      const shaderProgram=C.ShaderProgram.fromCache({context,vertexShaderSource:vertex,fragmentShaderSource:fragment,
        attributeLocations:{a_pos:0,a_normal:1,a_paint:2,i_origin:3,i_axis:4,i_grid:5,i_tint:6,a_edges:7}});
      const renderState=C.RenderState.fromCache({depthTest:{enabled:true},cull:{enabled:true}});
      this.common={owner:this,modelMatrix:this.anchor,pass:C.Pass.OPAQUE,shaderProgram,renderState,
        boundingVolume:new C.BoundingSphere(camera.positionWC,MID+140),uniformMap:this.shader.uniformMap};
    }
    const eye=C.Matrix4.multiplyByPoint(this.inverse,camera.positionWC,new C.Cartesian3());
    const dir=C.Matrix4.multiplyByPointAsVector(this.inverse,camera.directionWC,new C.Cartesian3());
    const up=C.Matrix4.multiplyByPointAsVector(this.inverse,camera.upWC,new C.Cartesian3());
    const fov=Math.tan(camera.frustum.fovy/2),aspect=camera.frustum.aspectRatio;
    if(C.Cartesian3.distance(eye,this.eye)>.45 || C.Cartesian3.dot(dir,this.direction)<.99998 ||
       this.aspect!==aspect || this.fov!==fov || C.Cartesian3.dot(up,this.up)<.99998){
      const start=performance.now();
      this.eye=eye;this.direction=dir;this.aspect=aspect;this.fov=fov;this.up=up;
      const right=C.Cartesian3.cross(dir,up,new C.Cartesian3());
      const planes=[];
      for(const sign of [-1,1])for(const axis of [right,up]){
        const k=fov*(axis===right?aspect:1)+.035;
        planes.push({x:dir.x*k+axis.x*sign,y:dir.y*k+axis.y*sign,z:dir.z*k+axis.z*sign});
      }
      C.Cartesian3.clone(camera.positionWC,this.common.boundingVolume.center);
      for(const b of Object.values(this.batches))b.count=0;
      for(const g of this.groups){
        const dx=g.x-eye.x,dy=g.y-eye.y;
        if(dx*dx+dy*dy>(MID+g.r)**2)continue;
        for(const wall of g.walls)emitWall(wall,eye,dir,this.batches,planes);
      }
      const stats={bays:0,parts:0,draws:0,triangles:0};
      for(const [name,b] of Object.entries(this.batches)){
        if(!b.count)continue;
        b.upload(context,this.common);
        stats.draws++;
        stats[types.slice(1,9).includes(name)?'bays':'parts']+=b.count;
        stats.triangles+=b.count*b.geometry.length/42;
      }
      stats.update_ms=performance.now()-start;
      this.stats=stats;
    }
    for(const b of Object.values(this.batches))if(b.count)frame.commandList.push(b.command);
  }
  isDestroyed(){return false}
  destroy(){
    for(const b of Object.values(this.batches))b.command?.vertexArray.destroy();
    this.common?.shaderProgram.destroy();
    return C.destroyObject(this);
  }
}

export async function install(scene,anchor,shader){
  const response=await fetch('/modules.bin');
  if(!response.ok)throw Error('Missing modules.bin');
  const walls=cellIndex(await response.arrayBuffer());
  window.facades=scene.primitives.add(new Facades(walls,anchor,shader));
  const ready=window.lookReady;
  window.lookReady=()=>ready() && !!window.facades.common;
}

// Ray against a shallow virtual room behind each pane. Use the same atlas bay for
// the far wall, and keep frames, curtains and the view-dependent reflection separate.
export const roomFunctions=`
vec3 roomBehindGlass(vec3 original,vec2 uv,float style,vec3 view,vec3 n,vec3 tint,float weight){
  vec2 bays=uv*8.;
  vec2 cell=floor(bays);
  vec2 local=fract(bays);
  vec4 rect=style<1.5?vec4(.255,.26,.745,.89):
            style<2.5?vec4(.193,.236,.807,.86):
            style<3.5?vec4(.24,.27,.765,.895):
            style<4.5?vec4(.23,.22,.78,.89):
            style<5.5?vec4(.16,.186,.84,.889):
            style<6.5?vec4(.043,.224,.957,.86):vec4(.047,.133,.953,.866);
  vec2 point=(local-rect.xy)/(rect.zw-rect.xy);
  if(min(point.x,point.y)<=0. || max(point.x,point.y)>=1.)return original;
  float random=kitHash(cell+style*6.42);
  vec2 slope=vec2(dot(view.xy,vec2(-n.y,n.x)),-view.z)/max(.15,-dot(n,view));
  slope*=vec2(1.,.78)*mix(.48,1.15,random);
  vec2 exitDist=(step(vec2(0.),slope)-point)/(slope+vec2(1.e-5));
  float depth=min(1.,min(exitDist.x,exitDist.y));
  vec2 q=point+slope*depth;
  float side=1.-smoothstep(.94,1.,depth);
  if(exitDist.x<exitDist.y)q.x=mix(q.x,slope.x>0.?depth:1.-depth,side);
  else q.y=mix(q.y,slope.y>0.?depth:1.-depth,side);
  vec2 farUV=(cell+mix(rect.xy,rect.zw,.04+.92*q))*.125;
  vec3 room=pow(kitSurface(style,farUV),vec3(2.2))*tint;
  vec3 paint=mix(vec3(.10,.085,.06),vec3(.045,.055,.068),random);
  room=mix(room,mix(room*.37,paint*tint,.42),side);
  // An opaque window plane hides the edges of the room as the view turns.
  vec2 edge=min(point,1.-point);
  float opening=smoothstep(0.,.08,min(edge.x,edge.y));
  float mask=style<5.5?smoothstep(.015,.048,abs(point.x-.5)):1.;
  // Some panes have closed blinds. Avoid seeing both the flat and recessed light.
  float visible=style>=6.5?smoothstep(.24,.32,random):.38+.12*random;
  return mix(original,room,weight*opening*mask*visible);
}
`;
export const roomSample=`
  if(kitID>=1. && kitID<=12.){
    float metres=length(fsInput.attributes.positionEC);
    if(kitID<8.5 && metres<80.){
      float fade=1.-smoothstep(60.,80.,metres);
      base=roomBehindGlass(base,kitUV,kitID,view,n,fsInput.attributes.color_0.rgb,fade);
      // Shade the opening under its projecting head.
      float top=kitID<5.5?.24:.13;
      float y=fract(kitUV.y*8.)-top;
      base*=1.-fade*.33*(1.-smoothstep(0.,.11,y))*step(0.,y);
    }
    if(kitID>8.5 && metres<300.){
      float awning=(kitID==10. || kitID==12.)?.28:.14;
      float shade=smoothstep(awning-.02,awning+.02,kitUV.y)*(1.-smoothstep(awning,awning+.19,kitUV.y));
      base*=1.-.48*shade*(1.-smoothstep(245.,300.,metres));
    }
  }
`;
