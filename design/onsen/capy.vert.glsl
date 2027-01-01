#version 300 es
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec2 part;
uniform float time;
uniform vec2 pointer;
out vec3 surface;
out vec3 world;
flat out float material;

mat2 turn(float a){
  float c=cos(a), s=sin(a);
  return mat2(c,s,-s,c);
}
void main(){
  int animal=gl_InstanceID;
  const float scales[4]=float[4](1.,.88,.92,.6);
  const float angles[4]=float[4](.20,.62,2.5,1.35);
  const float phases[4]=float[4](0.,1.7,3.1,4.4);
  const vec3 centers[4]=vec3[4](vec3(-.95,0,.25),vec3(-2.25,0,-1.75),
    vec3(2.15,0,-1.35),vec3(.35,0,-2.3));
  float scale=scales[animal], angle=angles[animal], phase=phases[animal];
  vec3 at=centers[animal];
  bool accessory=part.y>=5.&&int(part.y)-5!=animal;
  bool typing=part.x==13.||part.y==2.||part.y==3.;
  if(accessory||(typing&&animal!=0)){
    gl_Position=vec4(2.,2.,2.,1.);
    return;
  }
  float clock=1.570796327*time;
  float localPhase=clock+phase;
  vec3 p=position*2., n=normal;
  material=part.x;
  if(part.y==0.){
    p+=.015*sin(localPhase+1.)*(p-vec3(-.72,-.18,0));
  } else if(part.y==2.||part.y==3.){
    float stroke=.05*max(0.,sin(10.*localPhase+(part.y==2.?0.:2.6)));
    p.y+=stroke*clamp((p.x+.1)/1.1,0.,1.);
  } else {
    if(part.y==4.) p.y=.17+(p.y-.17)*(1.-.61*smoothstep(.97,.995,sin(localPhase+1.)));
    mat2 pitch=turn(-.10+.12*pointer.y+.02*sin(2.*localPhase));
    mat2 yaw=turn(pointer.x*.16);
    p.xy=pitch*p.xy;
    n.xy=pitch*n.xy;
    p.xz=yaw*p.xz;
    n.xz=yaw*n.xz;
    p+=vec3(.1,.72,0);
  }
  p.y+=.035*sin(localPhase);
  p*=scale;
  p.xz=turn(angle)*p.xz;
  n.xz=turn(angle)*n.xz;
  world=p+at;
  surface=n;
  vec3 eye=vec3(-.9+.25*sin(clock),4.4,9.6);
  vec3 forward=normalize(vec3(.02,.60,-.5)-eye);
  vec3 right=normalize(cross(forward,vec3(0,1,0))), up=cross(right,forward);
  vec3 delta=world-eye;
  float z=dot(delta,forward);
  gl_Position=vec4(1.9*dot(delta,right),3.8*dot(delta,up),z-2.,z);
}
