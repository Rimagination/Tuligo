// Reusable Cesium look for Tuligo Geo tiles. The ENU frame is supplied by the viewer.
// This is a district preset. All texture reads are local, independent of building count.
const C = globalThis.Cesium;
const style = {grass: 7.4, asphalt: 6.8, pavement: 4.5, distance: 2350, skyOffset: 0.13};

// Decode the bundled Radiance RGBE probe once. Only the upper hemisphere is used.
async function skyProbe() {
  const response=await fetch('/sky.hdr');
  if(!response.ok) throw Error('Missing sky probe');
  const data=new Uint8Array(await response.arrayBuffer());
  const header=new TextDecoder().decode(data.subarray(0,256)).match(/-Y (\d+) \+X (\d+)\n/);
  if(!header) throw Error('Bad RGBE header');
  const w=Number(header[2]), h=Number(header[1]), stride=2;
  let offset=header.index+header[0].length;
  const canvas=document.createElement('canvas');
  canvas.width=w/stride; canvas.height=h/(2*stride);
  const ctx=canvas.getContext('2d'), pixels=ctx.createImageData(canvas.width,canvas.height);
  const scan=new Uint8Array(4*w);
  for(let y=0;y<h/2;y++){
    if(data[offset]!==2 || data[offset+1]!==2 || data[offset+2]*256+data[offset+3]!==w)
      throw Error('Bad RGBE scanline');
    offset+=4;
    for(let i=0;i<4*w;){
      const code=data[offset++], n=code>128?code-128:code;
      if(!n || offset>=data.length || n+i>4*w) throw Error('Bad RGBE run');
      if(code>128) scan.fill(data[offset++],i,i+n);
      else {scan.set(data.subarray(offset,offset+n),i);offset+=n}
      i+=n;
    }
    if(y%stride) continue;
    for(let x=0;x<w;x+=stride){
      const base=4*((canvas.height-1-y/stride)*canvas.width+x/stride);
      const power=2**(scan[x+w*3]-136)*1.25;
      for(let k=0;k<3;k++){
        const c=scan[x+w*k]*power;
        pixels.data[base+k]=255*Math.pow(c/(c+1),1/2.2);
      }
      pixels.data[base+3]=255;
    }
  }
  ctx.putImageData(pixels,0,0);
  return canvas.toDataURL('image/jpeg',0.90);
}

const env=`
vec3 horizon(vec3 dir){
    float u=atan(dir.y,dir.x)/6.2831853+0.5+${style.skyOffset};
    float h=asin(clamp(dir.z,0.,1.))*0.63662;
    vec3 c=texture(u_sky,vec2(fract(u),clamp(1.-h,0.004,0.996))).rgb;
    return mix(vec3(0.80,0.85,0.89),c,smoothstep(-.025,.21,dir.z));
}
`;

// A single orthographic light-space depth buffer, aligned with the baked tree shadows.
async function buildingDepth(prefix){
  const response=await fetch('/'+prefix+'district-depth.bin');
  if(!response.ok) throw Error('Missing district depth data');
  const src=new Int16Array(await response.arrayBuffer());
  const size=2048,depth=new Uint16Array(size*size);
  const x=i=>src[i]/16-src[i+1]/16*.48/1.3+size/2-.5;
  const y=i=>-src[i+2]/16-src[i+1]/16*.64/1.3+size/2-.5;
  for(let i=0;i<src.length;i+=9){
    const ax=x(i),ay=y(i),bx=x(i+3),by=y(i+3),cx=x(i+6),cy=y(i+6);
    const ux=bx-ax,uy=by-ay,vx=cx-ax,vy=cy-ay,d=ux*vy-vx*uy;
    if(Math.abs(d)<1e-5)continue;
    const x0=Math.max(0,Math.ceil(Math.min(ax,bx,cx))),x1=Math.min(size-1,Math.floor(Math.max(ax,bx,cx)));
    const y0=Math.max(0,Math.ceil(Math.min(ay,by,cy))),y1=Math.min(size-1,Math.floor(Math.max(ay,by,cy)));
    for(let r=y0;r<=y1;r++)for(let k=x0;k<=x1;k++){
      const a=((k-ax)*vy-(r-ay)*vx)/d,b=(ux*(r-ay)-uy*(k-ax))/d;
      if(a>=0&&b>=0&&a+b<=1){
        const q=r*size+k;
        depth[q]=Math.max(depth[q],src[i+1]*(1-a-b)+src[i+4]*a+src[i+7]*b+1024);
      }
    }
  }
  const buf=new Uint8Array(depth.length*4);
  for(let i=0;i<depth.length;i++){buf[4*i]=depth[i]>>8;buf[4*i+1]=depth[i]&255;buf[4*i+3]=255}
  return new C.TextureUniform({typedArray:buf,width:size,height:size,repeat:false});
}
export async function daylight(viewer,anchor,smoothRoads=false,aiKit=false,modular=false){
  const prefix=smoothRoads?'roads-':'';
  const atlas=aiKit?await import('/midtown-kit.js'):null;
  const details=modular?await import('/midtown-modules.js'):null;
  const scene=viewer.scene;
  const inv=C.Matrix3.transpose(C.Matrix4.getMatrix3(anchor,new C.Matrix3()),new C.Matrix3());
  const [sky,buildings,kit]=await Promise.all([skyProbe(),buildingDepth(prefix),C.Model.fromGltfAsync({
    url:'/'+prefix+'street-kit.glb',modelMatrix:anchor,forwardAxis:C.Axis.X,shadows:C.ShadowMode.ENABLED,
    distanceDisplayCondition:new C.DistanceDisplayCondition(0,3200)})]);
  scene.primitives.add(kit);
  kit.errorEvent.addEventListener(e=>window.faults.push(String(e)));
  viewer.shadows=true;
  scene.shadowMap.enabled=true;
  scene.shadowMap.size=2048;
  scene.shadowMap.maximumDistance=520;
  scene.shadowMap.darkness=0.42;
  scene.shadowMap.softShadows=true;
  scene.light.intensity=3.25;
  scene.light.color=new C.Color(1.0,0.954,0.875,1);
  scene.postProcessStages.ambientOcclusion.uniforms.intensity=1.1;
  const stage=scene.postProcessStages.add(new C.PostProcessStage({
    name:'tuligo-atmosphere',
    uniforms:{u_sky:sky,u_local:inv},
    fragmentShader:`
    uniform sampler2D colorTexture;
    uniform sampler2D depthTexture;
    uniform sampler2D u_sky;
    uniform mat3 u_local;
    in vec2 v_textureCoordinates;
    ${env}
    void main(){
      vec2 uv=v_textureCoordinates;
      float z=czm_unpackDepth(texture(depthTexture,uv));
      vec3 c=texture(colorTexture,uv).rgb;
      vec4 p=czm_windowToEyeCoordinates(gl_FragCoord.xy,max(z,0.000001));
      vec3 dir=u_local*czm_inverseViewRotation*normalize(p.xyz);
      bool skyPixel=z>=1.0 || z<=0.;
      if(skyPixel){
        c=horizon(dir);
      } else {
        float dist=length(p.xyz/max(1.e-8,p.w));
        float haze=1.-exp(-min(dist,8000.)/${style.distance.toFixed(1)});
        c=pow(max(vec3(0.),c),vec3(.94))*vec3(1.03,1.01,1.);
        c=mix(c,vec3(.74,.81,.875),min(.55,haze*.76));
      }
      out_FragColor=vec4(c,1.);
    }`
  }));
  const tex=(url,repeat=true)=>({type:C.UniformType.SAMPLER_2D,
    value:new C.TextureUniform({url,repeat,minificationFilter:repeat?C.TextureMinificationFilter.LINEAR_MIPMAP_LINEAR:C.TextureMinificationFilter.LINEAR})});
  const extra=atlas?.uniforms(tex)??{};
  const shader=new C.CustomShader({
    uniforms:{u_local:{type:C.UniformType.MAT3,value:inv},u_sky:tex(sky,false),u_depth:{type:C.UniformType.SAMPLER_2D,value:buildings},
      u_grass:tex('/grass.jpg'),u_asphalt:tex('/asphalt.jpg'),u_paving:tex('/paving.jpg'),u_stone:tex('/concrete.jpg'),...extra},
    fragmentShaderText:`
    ${env}
    ${atlas?.functions??''}
    ${details?.roomFunctions??''}
    vec3 surface(sampler2D s, vec2 uv){
      vec3 a=texture(s,uv).rgb;
      vec3 b=texture(s,mat2(.34,-.94,.94,.34)*uv*.32).rgb;
      return mix(a,b,0.30);
    }
    void fragmentMain(FragmentInput fsInput, inout czm_modelMaterial material){
      vec3 p=fsInput.attributes.positionMC;
      if(length(p)<1.6) return;
      vec3 base=material.diffuse;
      vec3 n=normalize(u_local*czm_inverseViewRotation*material.normalEC);
      vec3 view=normalize(u_local*czm_inverseViewRotation*fsInput.attributes.positionEC);
      vec2 xy=vec2(p.x,-p.z);
      vec3 result=base;
      if(n.z>0.5){
        if(base.g>base.r*1.35 && base.g>base.b*1.3){
          vec3 g=surface(u_grass,xy/${style.grass});
          result=vec3(0.119,0.238,0.06)*pow(max(.15,g.g/.45),1.75)*clamp(base.g/.33,.24,1.);
        }else if(base.b>base.r*2.0 && base.g>base.r*1.45){
          vec2 waves=texture(u_asphalt,xy/11.).rg-0.45;
          vec3 r=reflect(view,normalize(vec3(waves*.32,1.)));
          float f=pow(1.-abs(view.z),3.);
          float mask=clamp(base.g/.26,.24,1.);
          result=vec3(.009,.065,.076)*(1.+waves.r)*mask;
          material.emissive+=pow(horizon(r),vec3(2.2))*(0.07+0.30*f)*(1.+waves.r*.62)*mask;
          material.roughness=.19;
        }else if(max(base.r,max(base.g,base.b))<.165 && base.b>base.r){
          vec3 a=surface(u_asphalt,xy/${style.asphalt});
          result=vec3(.092,.095,.098)*pow(max(.08,a.r/.43),1.8)*clamp(base.b/.116,.3,1.);
          material.roughness=.84;
        }else if(base.r>.47 && base.g>.43 && base.r>base.b && base.b<.57){
          vec3 a=surface(u_paving,xy/${style.pavement});
          result=vec3(.46,.438,.398)*pow(max(.18,a.g/.55),1.6);
        }else{
          vec3 a=surface(u_stone,xy/9.);
          result=base*(.43+.9*a.g);
        }
      }else if(abs(n.z)<.28){
        vec2 wall=vec2(dot(vec2(n.y,-n.x),xy),p.y);
        float patina=texture(u_stone,wall/vec2(6.2,9.8)).g;
        ${atlas?.sample??''}
        ${details?.roomSample??''}
        float glass=smoothstep(.008,.055,base.b-base.r);
        float f=pow(1.-abs(dot(view,n)),3.);
        vec3 r=reflect(view,n);
        vec3 refl=mix(vec3(.19,.24,.28),horizon(r),smoothstep(-.24,.10,r.z));
        material.emissive+=pow(refl,vec3(2.2))*glass*(.15+.34*f);
        result=base*mix(.56+.85*patina,.78,glass);
        material.roughness=mix(.78,.25,glass);
      }
      // A small diffuse skylight fill preserves detail on north-facing facades.
      material.emissive+=result*vec3(.18,.225,.29)*(.82+.18*n.z);
      vec2 lightUV=(xy-vec2(.48,.64)*p.y/1.3)/2048.+.5;
      vec2 packedDepth=texture(u_depth,lightUV).rg;
      float z=dot(packedDepth,vec2(256.,1.))*255./16.-64.;
      float shadow=smoothstep(2.,6.,z-p.y);
      material.diffuse=result*(1.-.68*shadow);
    }`
  });
  document.querySelector('aside small').textContent='TULIGO　/　曼哈顿日景';
  window.lookReady=()=>stage.ready && Object.keys(extra).every(k=>shader.uniformMap[k]()?.width>1);
  if(details)await details.install(scene,anchor,shader);
  return {customShader:shader,shadows:C.ShadowMode.RECEIVE_ONLY};
}
