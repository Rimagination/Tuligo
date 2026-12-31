// All three original atlases are bound once to the district shader.
// Rectangles below are in pixels, measured from the top left of each original.
export function uniforms(tex) {
  return {u_masonry:tex('/kit/masonry.jpg'), u_towers:tex('/kit/towers.jpg'),
          u_lobby:tex('/kit/lobby.jpg')};
}

export const functions=`
vec3 kitRead(sampler2D sheet, vec4 rect, vec2 uv, vec2 continuous) {
  vec2 size=vec2(textureSize(sheet,0));
  vec2 delta=(rect.zw-rect.xy)/size;
  // Differentiate before repeating, so a wrap never selects a coarse mip.
  vec2 dx=dFdx(continuous)*delta, dy=dFdy(continuous)*delta;
  vec2 pad=min(vec2(.18),max(abs(dx),abs(dy))*.65/delta);
  vec2 q=rect.xy/size+clamp(fract(uv),pad,1.-pad)*delta;
  vec2 flip=vec2(1.,-1.);
  return textureGrad(sheet,vec2(q.x,1.-q.y),dx*flip,dy*flip).rgb;
}

// Discrete choices in facade space stay fixed when the camera moves.
float kitHash(vec2 cell) {
  vec3 p=fract(cell.xyx*vec3(.1031,.1030,.0973));
  p+=dot(p,p.yzx+33.33);
  return fract((p.x+p.y)*p.z);
}
vec3 kitSurface(float id, vec2 uv) {
  if(id>8.5){
    float top=(id-9.)*313.5;
    float offset=uv.x-16.5;
    float col=offset+.5;
    if(abs(offset)>.5) {
      float bay=floor((abs(offset)-.5)/.36);
      float left=mod(bay,2.)<.5?0.:.64;
      col=left+mod(abs(offset)-.5,.36);
      if(offset<0.)col=1.-col;
    }
    return kitRead(u_lobby,vec4(2.,top+3.,1252.,top+311.),vec2(col,uv.y),uv);
  }
  vec2 bays=uv*8.;
  vec2 cells=vec2(id>6.5?8.:4.,3.);
  vec2 cell=floor(bays);
  float col=floor(kitHash(cell+id)*cells.x);
  float row=floor(kitHash(vec2(id,cell.y)+8.5)*3.);
  vec2 grid=(vec2(col,row)+fract(bays))/cells;
  if(id<4.5){
    vec4 box=id<1.5 ? vec4(16.,3.,625.,625.) :
             id<2.5 ? vec4(653.,3.,1250.,617.) :
             id<3.5 ? vec4(16.,630.,625.,1250.) :
                      vec4(651.,632.,1251.,1249.);
    return kitRead(u_masonry,box,grid,bays/cells);
  }
  vec4 box=id<5.5 ? vec4(12.,16.,617.,624.) :
           id<6.5 ? vec4(630.,31.,1251.,625.) :
           id<7.5 ? vec4(4.,648.,624.,1228.) :
                    vec4(633.,647.,1251.,1225.);
  return kitRead(u_towers,box,grid,bays/cells);
}
`;

export const sample=`
  vec2 kitUV=fsInput.attributes.texCoord_0;
  float kitID=floor((kitUV.x+.25)/64.);
  if(kitID>=1. && kitID<=12.){
    kitUV.x-=kitID*64.;
    vec3 srgb=kitSurface(kitID,kitUV);
    base=pow(srgb,vec3(2.2))*fsInput.attributes.color_0.rgb;
    if(kitID<8.5){
      float pane=kitHash(floor(kitUV*8.)+kitID*5.6);
      float glassMask=1.-smoothstep(.29,.53,srgb.r);
      base*=mix(1.,.68+.68*pane,glassMask);
    }
    if(kitID>8.5){
      // Window displays and warm interior lamps remain legible in shadow.
      float glow=smoothstep(.09,.34,srgb.r-srgb.b)*smoothstep(.34,.92,srgb.r);
      material.emissive+=base*(.15+.52*glow);
    }
  }
`;
