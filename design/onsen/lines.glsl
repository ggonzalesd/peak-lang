#version 300 es
precision highp float; precision highp sampler2D;
uniform sampler2D paint, info; uniform vec2 res; uniform bool floating, ember; out vec4 color;
const vec3 INK=vec3(.082,.090,.122), CREAM=vec3(.965,.953,.933);
float halftone(vec2 pixel, float coverage){
  vec2 cell=fract(pixel/max(5.,res.y/52.))-.5;
  float radius=coverage*.78;
  return (1.-smoothstep(radius-.07,radius+.07,length(cell)))*smoothstep(0.,.12,coverage);
}
void main(){
  ivec2 p=ivec2(gl_FragCoord.xy), top=ivec2(res)-1; vec4 a=texelFetch(info,p,0); vec3 c=texelFetch(paint,p,0).rgb;
  float id=floor(a.w/100.), t=a.w-id*100.; float R=max(1.,res.y/300.); float strong=0., soft=0.; bool both=id==1.;
  for(int i=0;i<8;i++){ float g=6.2831853*float(i)/8.; for(int k=1;k<=2;k++){
    ivec2 o=ivec2(round(vec2(cos(g),sin(g))*R*float(k)*.5));
    vec4 b=texelFetch(info,clamp(p+o,ivec2(0),top),0), z=texelFetch(info,clamp(p-o,ivec2(0),top),0);
    float t3=z.w-floor(z.w/100.)*100.;
    float i2=floor(b.w/100.), t2=b.w-i2*100.;
    bool flat_=(id==20.||id==9.||id==30.)&&(i2==20.||i2==9.||i2==30.);
    bool face=(id==17.||i2==17.||id==13.||i2==13.||id==16.||i2==16.||id==14.||i2==14.||id==15.||i2==15.);
    bool far=abs(t2+t3-2.*t)>.22&&abs(t-t2)>.2;
    if(id==1.&&i2==1.){ if(abs(t2+t3-2.*t)>.14&&abs(t2-t)>.16) soft=1.; }
    else if(!face||far){ if((id!=i2&&!flat_)||far&&!flat_) strong=1.; else if(!flat_&&dot(a.xyz,b.xyz)<.35) strong=1.; }
    if(flat_&&id!=i2&&!(id==30.||i2==30.)) strong=1.;
  }}
  c=mix(c,INK,strong); if(soft>0.) c=vec3(1.,.62,.49);
  float s=texelFetch(paint,p,0).a; if(s<.009) c=INK; if(s<0.) c=CREAM;
  if(floating){
    vec2 uv=gl_FragCoord.xy/res;
    vec2 point=(uv-vec2(.56,.5))*vec2(2.,1.);
    if(id==30.){
      float disc=length(point-vec2(0.,.23));
      float opacity=halftone(gl_FragCoord.xy,1.-smoothstep(.11,.268,disc));
      vec3 sun=ember?vec3(1.,.58,.42):vec3(1.,.62,.49);
      color=vec4(sun*opacity,opacity);
      return;
    }
    if(ember && id==20.) c=mix(c,vec3(.58,.10,.18),.28);
    if(id==9.) c=ember?vec3(.40,.32,.42):vec3(1.,.85,.75);
    float edge=length((uv-vec2(.50,.48))*vec2(1.95,1.58));
    float cover=(id==8.||id==9.||id==20.)?1.-smoothstep(.73,.97,edge):1.;
    if(id==9.) cover*=smoothstep(.27,.63,1.-uv.y);
    float opacity=halftone(gl_FragCoord.xy,cover);
    color=vec4(c*opacity,opacity);
    return;
  }
  color=vec4(c,1.);
}
