#version 300 es
precision highp float;
in vec3 surface;
in vec3 world;
flat in float material;
uniform float time;
out vec4 hit;
void main(){
  vec3 eye=vec3(-.9+.25*sin(1.570796327*time),4.4,9.6);
  hit=vec4(normalize(surface),material*100.+distance(world,eye));
}
