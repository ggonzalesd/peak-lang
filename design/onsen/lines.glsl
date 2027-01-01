#version 300 es
precision highp float; precision highp sampler2D;
uniform sampler2D paint, info; uniform vec2 res; uniform bool floating, ember; out vec4 color;
const vec3 INK=vec3(.082,.090,.122), CREAM=vec3(.965,.953,.933);
float halftone(vec2 pixel, float coverage){
  vec2 cell=fract(pixel/max(5.,res.y/52.))-.5;
  float radius=coverage*.78;
  return (1.-smoothstep(radius-.07,radius+.07,length(cell)))*smoothstep(0.,.12,coverage);
}
// Opposite neighbours share the same depth test.
void edge(vec4 a, vec4 b, vec4 z, float id, float t, inout float strong){
  float i2=floor(b.w/100.), t2=b.w-i2*100.;
  // Limbs and head overlap the torso, but share a continuous coat.
  if(id==1.&&i2==1.) return;
  float t3=z.w-floor(z.w/100.)*100.;
  float delta=abs(t2+t3-2.*t);
  bool flat_=(id==20.||id==9.||id==30.)&&(i2==20.||i2==9.||i2==30.);
  if(flat_){
    if(id!=i2&&id!=30.&&i2!=30.) strong=1.;
    return;
  }
  bool face=(id>=13.&&id<=17.)||(i2>=13.&&i2<=17.);
  bool far=delta>.22&&abs(t-t2)>.2;
  if(far||(!face&&(id!=i2||dot(a.xyz,b.xyz)<.35))) strong=1.;
}
void main(){
  ivec2 p=ivec2(gl_FragCoord.xy), top=ivec2(res)-1;
  vec4 a=texelFetch(info,p,0), base=texelFetch(paint,p,0);
  vec3 c=base.rgb;
  float id=floor(a.w/100.), t=a.w-id*100.;
  float strong=0.;
  const ivec2 axes[4]=ivec2[4](ivec2(1,0),ivec2(0,1),ivec2(1,1),ivec2(1,-1));
  for(int i=0;i<4;i++){
    ivec2 o=axes[i];
    vec4 b=texelFetch(info,clamp(p+o,ivec2(0),top),0);
    vec4 z=texelFetch(info,clamp(p-o,ivec2(0),top),0);
    edge(a,b,z,id,t,strong);
    edge(a,z,b,id,t,strong);
  }
  c=mix(c,INK,strong);
  float s=base.a; if(s<.009) c=INK; if(s<0.) c=CREAM;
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
