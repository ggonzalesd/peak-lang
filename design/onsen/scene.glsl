#version 300 es
precision highp float;
uniform vec2 res; uniform float time; uniform highp sampler2D animal;
layout(location=0) out vec4 color; layout(location=1) out vec4 info;
const float T = 4.0;
#define W(k) (6.2831853 * float(k) * time / T)
float hash(vec3 p){ p = fract(p * vec3(.1031,.1030,.0973)); p += dot(p, p.yxz + 33.33); return fract((p.x + p.y) * p.z); }
float noise(vec3 p){ vec3 i=floor(p), f=fract(p); f=f*f*(3.-2.*f);
  return mix(mix(mix(hash(i),hash(i+vec3(1,0,0)),f.x),mix(hash(i+vec3(0,1,0)),hash(i+vec3(1,1,0)),f.x),f.y),
             mix(mix(hash(i+vec3(0,0,1)),hash(i+vec3(1,0,1)),f.x),mix(hash(i+vec3(0,1,1)),hash(i+vec3(1,1,1)),f.x),f.y),f.z); }
mat2 rot(float a){ float c=cos(a), s=sin(a); return mat2(c,-s,s,c); }
float smin(float a,float b,float k){ float h=max(k-abs(a-b),0.)/k; return min(a,b)-h*h*k*.25; }
float box(vec3 p, vec3 b, float r){ vec3 q=abs(p)-b+r; return length(max(q,0.))+min(max(q.x,max(q.y,q.z)),0.)-r; }
float ell(vec3 p, vec3 r){ float a=length(p/r), b=length(p/(r*r)); return a*(a-1.)/b; }
float cap(vec3 p, vec3 a, vec3 b, float r){ vec3 pa=p-a, ba=b-a; return length(pa-ba*clamp(dot(pa,ba)/dot(ba,ba),0.,1.))-r; }
vec2 mn(vec2 a, vec2 b){ return a.x<b.x?a:b; }

// 1 fur 2 dark 3 orange 4 leaf 5 towel 6 duck 7 beak 8 rock 9 snow 10 wood 11 metal 12 screen 13 glasses 14 towel stripe 15 lantern light 16 pink
vec2 fruit(vec3 p, float r){
  vec2 d = vec2(ell(p, vec3(r, r*.9, r)), 3.);
  vec3 q = p - vec3(r*.35, r*1.1, 0.); q.xy = rot(-.5)*q.xy;
  return mn(d, mn(vec2(ell(q, vec3(r*.45, r*.09, r*.22)), 4.), vec2(cap(p, vec3(0,r*.8,0), vec3(0,r*1.05,0), r*.06), 4.)));
}
vec2 thing(vec3 p, int kind){
  if (kind == 0) return fruit(p - vec3(0,.27,0), .3);
  if (kind == 1) { // A folded towel.
    vec3 q = p - vec3(0,.1,0); q.xz = rot(.25)*q.xz;
    float d = min(box(q, vec3(.34,.075,.27), .07), box(q-vec3(0,.14,0), vec3(.33,.07,.26), .065));
    return vec2(d, abs(abs(q.z)-.16) < .035 ? 14. : 5.);
  }
  if (kind == 2) { // A rubber duck.
    vec3 q = p - vec3(0,.2,0);
    float d = smin(ell(q, vec3(.3,.2,.22)), length(q-vec3(.14,.28,0))-.17, .08);
    d = smin(d, ell(q-vec3(-.28,.12,0), vec3(.1,.11,.09)), .1);
    vec2 r = vec2(d, 6.);
    r = mn(r, vec2(ell(q-vec3(.34,.25,0), vec3(.1,.035,.08)), 7.));
    return mn(r, vec2(length(vec3(q.x-.25,q.y-.34,abs(q.z)-.1))-.026, 2.));
  }
  vec2 a = fruit(p - vec3(0,.2,0), .22); // Two small ones, one on the other.
  return mn(a, fruit(p - vec3(.01,.52,0), .15));
}
// The head looks to +x. `up` is how high it floats.
vec2 capy(vec3 p, int kind, float ph){
  float bob = .035*sin(W(1)+ph);
  p.y -= bob;
  vec3 b = p - vec3(-.72,-.18,0);
  float breathe = 1.+.015*sin(W(1)+ph+1.);
  float d = ell(b, vec3(1.05,.68,.74)*breathe);
  vec3 h = p - vec3(.1,.72,0);
  h.xy=rot(.05*sin(W(1)+ph))*h.xy;
  float neck = cap(p, vec3(-.45,.2,0), vec3(-.05,.62,0), .42);
  float skull = ell(h-vec3(-.22,.04,0), vec3(.5,.42,.43));
  float snout = box(h-vec3(.34,-.05,0), vec3(.42,.31,.3), .2);
  float head = smin(skull, snout, .28);
  d = smin(smin(d, neck, .3), head, .22);
  vec3 e = vec3(h.x, h.y, abs(h.z));
  float wig = .12*pow(max(0., sin(W(1)+ph*2.)), 12.)*sin(W(12));
  vec3 ear = e - vec3(-.5,.42,.3); ear.xy = rot(wig)*ear.xy;
  d = smin(d, ell(ear, vec3(.13,.15,.09)), .06);
  vec2 r = vec2(d, 1.);
  // The inside of the ear and the nose.
  r = mn(r, vec2(ell(ear-vec3(.045,.0,.035), vec3(.07,.09,.06)), 16.));
  r = mn(r, vec2(ell(vec3(h.x-.74, h.y-.10, abs(h.z)-.11), vec3(.04,.06,.05)), 17.));
  float blink = kind==2 ? smoothstep(.97,.995,sin(W(1)+1.+ph)) : 0.;
  vec3 q0 = e-vec3(.06,.17,.40);
  r = mn(r, vec2(cap(q0, vec3(-.075,0,0), vec3(.075,0,0), .036-.022*blink), 17.));
  vec3 o = h - vec3(-.2,.43,0);
  o.xy = rot(.05*sin(W(1)+ph+.8))*o.xy;
  return mn(r, thing(o, kind));
}
vec3 laptop(vec3 p){ // To the place of the tray.
  p -= vec3(.62,.0,.55); p.xz = rot(-.62)*p.xz; p.y -= .03*sin(W(1)+2.); return p;
}
vec2 tray(vec3 w){
  vec3 p = laptop(w);
  vec2 r = vec2(1e3,0.);
  float d = box(p-vec3(0,.1,0), vec3(.62,.09,.82), .05);
  d = max(d, -box(p-vec3(0,.2,0), vec3(.55,.09,.75), .04));
  r = vec2(d, 10.);
  r = mn(r, vec2(box(p-vec3(-.02,.2,0), vec3(.36,.028,.5), .025), 11.));
  vec3 s = p-vec3(.33,.225,0); s.xy = rot(.28)*s.xy;
  float scr = box(s-vec3(.0,.36,0), vec3(.022,.36,.5), .02);
  bool front = s.x < -.012 && abs(s.z) < .46 && abs(s.y-.36) < .32;
  return mn(r, vec2(scr, front ? 12. : 11.));
}
vec3 P0=vec3(-.95,0,.25), P1=vec3(-2.25,0,-1.75), P2=vec3(2.15,0,-1.35), P3=vec3(.35,0,-2.3);
float A0=.20, A1=.62, A2=2.5, A3=1.35;
vec2 one(vec3 p, vec3 at, float a, float s, int kind, float ph){
  p-=at;
  // An enclosing box gives a safe step without evaluating every facial detail.
  vec3 gap=abs(p-vec3(-.4,.48,0.)*s)-vec3(1.5,1.45,.87)*s;
  float bound=max(gap.x,max(gap.y,gap.z));
  if(bound>.18) return vec2(bound,1.);
  p.xz=rot(a)*p.xz; vec2 r=capy(p/s,kind,ph); return vec2(r.x*s*.9,r.y);
}
vec2 herd(vec3 p){
  vec2 r = one(p,P1,A1,.88,1,1.7);
  r = mn(r, one(p,P2,A2,.92,2,3.1));
  return mn(r, one(p,P3,A3,.6,3,4.4));
}
float rocks(vec3 p, float R, float n, float size, float seed){
  float a=atan(p.z,p.x), c=6.2831853/n, k=floor(a/c), d=1e3;
  for(float j=0.;j<2.;j++){ float i=k+j; float id=mod(i+n*4.,n); float h=hash(vec3(id,seed,3.)), g=hash(vec3(id,seed,9.));
    float t=i*c+(h-.5)*c*.3; vec3 q=p-vec3(cos(t)*R,.02+.1*g,sin(t)*R); q.xz=rot(-t)*q.xz;
    d=min(d, ell(q, size*vec3(.85+.3*h,.62+.45*g,1.05+.2*g))); }
  return d;
}
vec2 lantern(vec3 p){
  p-=vec3(-3.9,0,-3.9); float far=length(p-vec3(0,1.2,0))-2.; if(far>.5) return vec2(far,8.);
  float d=box(p-vec3(0,.3,0),vec3(.5,.14,.5),.06);
  d=min(d,box(p-vec3(0,.9,0),vec3(.17,.6,.17),.05));
  d=min(d,box(p-vec3(0,1.5,0),vec3(.46,.09,.46),.05));
  float room=box(p-vec3(0,1.85,0),vec3(.34,.3,.34),.04);
  room=max(room,-min(box(p-vec3(0,1.85,0),vec3(.2,.19,1.),.03),box(p-vec3(0,1.85,0),vec3(1.,.19,.2),.03)));
  d=min(d,room);
  float k=clamp((p.y-2.1)/.5,0.,1.); d=min(d,box(p-vec3(0,2.3,0),vec3(.68-.5*k,.2,.68-.5*k),.05)*.7);
  vec2 r=vec2(d,8.); r=mn(r,vec2(length(p-vec3(0,2.6,0))-.13,8.));
  return mn(r,vec2(box(p-vec3(0,1.85,0),vec3(.22),.05),15.));
}
vec2 map(vec3 p){
  vec2 r=herd(p);
  r=mn(r,tray(p));
  float l=length(p.xz);
  // Both rings sit below y=.75. Most samples above the pool miss them.
  float rim=max(p.y-.75,max(3.08-l,l-4.92))*.8;
  if(rim<r.x){
    if(rim>.12) r=vec2(rim,8.);
    else {
      float d=rocks(p,3.75,19.,.55,1.);
      d=min(d,rocks(p,4.3,17.,.5,7.));
      r=mn(r,vec2((d+.03*(noise(p*5.)-.5))*.8,8.));
    }
  }
  if(3.85-l<r.x){
    float g=p.y-.28-.12*smoothstep(4.,8.,l)-.1*noise(vec3(p.xz*.7,0.));
    r=mn(r,vec2(max(g*.7,3.85-l),9.));
  }
  r=mn(r,lantern(p));
  // A bucket with fruit.
  vec3 q=p-vec3(3.35,.45,2.75); float far=length(q)-1.3;
  if(far>.4) r=mn(r,vec2(far,10.)); else {
    float c=length(q.xz); float w=max(abs(c-.42-.06*q.y)-.04,abs(q.y-.18)-.36);
    w=min(w,max(c-.42,abs(q.y+.1)-.05)); r=mn(r,vec2(w*.9,10.));
    r=mn(r,vec2(min(length(vec2(c-.47-.06*q.y,q.y-.3))-.03,length(vec2(c-.45,q.y-.02))-.03),11.));
    r=mn(r,fruit(q-vec3(-.15,.42,.1),.21)); r=mn(r,fruit(q-vec3(.2,.44,-.05),.2)); r=mn(r,fruit(q-vec3(-.02,.45,-.24),.19)); r=mn(r,fruit(q-vec3(.03,.66,.02),.2));
  }
  return r;
}
float waterh(vec2 p){ return .012*sin(p.x*3.+W(1))*sin(p.y*2.6-W(1))+.006*sin(p.x*7.-p.y*5.+W(2)); }
vec2 march(vec3 ro, vec3 rd, float far, int n){
  // Above the lantern there is only sky.
  float t=(2.8-ro.y)/rd.y; vec2 h=vec2(0.);
  for(int i=0;i<n;i++){ if(t>far) break; h=map(ro+rd*t); if(h.x<.0006*t+.0004) break; t+=h.x*.9; }
  return t>far?vec2(-1.):vec2(t,h.y);
}
vec3 normal(vec3 p){ vec2 e=vec2(.0015,-.0015); return normalize(e.xyy*map(p+e.xyy).x+e.yyx*map(p+e.yyx).x+e.yxy*map(p+e.yxy).x+e.xxx*map(p+e.xxx).x); }
// Project the animated silhouettes onto the light ray instead of marching a second ray.
float shade(vec3 p, vec3 light, vec3 center, vec3 axes){
  vec3 q=(center-p)/axes, ray=light/axes;
  float t=dot(q,ray)/dot(ray,ray);
  if(t<=0.) return 1.;
  return smoothstep(.83,1.03+.12*t,length(q-ray*t));
}
float animalShade(vec3 p, vec3 light, vec3 at, float angle, float size, float phase){
  p=(p-at)/size;
  p.y-=.035*sin(W(1)+phase);
  p.xz=rot(angle)*p.xz;
  light.xz=rot(angle)*light.xz;
  float body=shade(p,light,vec3(-.72,-.18,0),vec3(1.05,.68,.74));
  float head=shade(p,light,vec3(.05,.72,0),vec3(.72,.42,.42));
  return min(body,head);
}
float shadow(vec3 p, vec3 light){
  float sh=animalShade(p,light,P0,A0,1.,0.);
  sh=min(sh,animalShade(p,light,P1,A1,.88,1.7));
  sh=min(sh,animalShade(p,light,P2,A2,.92,3.1));
  sh=min(sh,animalShade(p,light,P3,A3,.6,4.4));
  sh=min(sh,shade(laptop(p),vec3(rot(-.62)*light.xz,light.y).xzy,vec3(0,.1,0),vec3(.7,.12,.95)));
  return min(sh,shade(p,light,vec3(-3.9,1.4,-3.9),vec3(.47,1.3,.47)));
}
vec3 L=normalize(vec3(-.55,.95,.62));
vec3 sky(vec3 rd){ float y=rd.y; vec3 c=mix(vec3(.95,.33,.16),vec3(.30,.095,.13),smoothstep(-.30,-.10,y)); return mix(c,vec3(.035,.03,.075),smoothstep(-.15,.06,y)); }
const vec3 INK=vec3(.082,.090,.122), ORANGE=vec3(1.,.353,.212), CREAM=vec3(.965,.953,.933), PEACH=vec3(1.,.847,.792), SAND=vec3(.965,.937,.894), CORAL=vec3(1.,.62,.49), LEAF=vec3(.082,.090,.122), YELLOW=vec3(1.,.80,.27);
// The color with light, and the one of the shadow.
void paint(float m, out vec3 a, out vec3 b){
  a=CREAM; b=vec3(.80,.755,.72);
  if(m<1.5){ a=vec3(.205,.220,.295); b=INK; }
  else if(m<2.5){ a=INK; b=INK; }
  else if(m<3.5){ a=ORANGE; b=vec3(.80,.19,.10); }
  else if(m<4.5){ a=vec3(.22,.24,.32); b=INK; }
  else if(m<5.5){ }
  else if(m<6.5){ a=YELLOW; b=vec3(.95,.60,.16); }
  else if(m<7.5){ a=ORANGE; b=ORANGE; }
  else if(m<8.5){ a=CREAM; b=vec3(.77,.72,.70); }
  else if(m<9.5){ a=SAND; b=vec3(.90,.81,.75); }
  else if(m<10.5){ a=vec3(1.,.83,.42); b=vec3(.93,.62,.25); }
  else if(m<11.5){ a=vec3(1.); b=vec3(.80,.78,.79); }
  else if(m==13.){ a=CREAM; b=CREAM; }
  else if(m==14.){ a=ORANGE; b=vec3(.80,.19,.10); }
  else if(m==15.){ a=YELLOW; b=YELLOW; }
  else if(m==16.){ a=ORANGE; b=ORANGE; }
  else if(m==17.){ a=CREAM; b=CREAM; }
}
// Dots that grow with v, from 0 to 1.
float dots(vec2 px, float v, float cell){ vec2 q=rot(.785)*px/cell; vec2 f=fract(q)-.5; float w=1.2/cell; float R=v*.78; return smoothstep(R+w,R-w,length(f)); }
vec3 code(vec3 w){
  vec3 p=laptop(w); vec3 s=p-vec3(.33,.225,0); s.xy=rot(.28)*s.xy;
  vec2 u=vec2((s.z+.46)/.92,(.68-s.y)/.64); vec3 c=INK;
  float y=u.y*7.+time/T*7.; float id=mod(floor(y),7.), f=fract(y);
  float x=u.x-(.08+.1*floor(3.*hash(vec3(id,2.,5.)))), a=.14+.12*hash(vec3(id,1.,1.)), b=.18+.2*hash(vec3(id,4.,2.));
  if(f>.24&&f<.76&&id!=4.){ if(x>0.&&x<a) c=ORANGE; else if(x>a+.05&&x<a+.05+b) c=id>4.?CORAL:CREAM; }
  return c;
}
float puff(vec2 uv, float x, float ph){ // A line of steam, as the waves of the logo.
  float k=fract(time/T+ph), y0=-.05+.62*k, len=.20*sin(3.14159*k);
  float y=clamp(uv.y,y0-len,y0+len); float X=x+.035*sin(y*19.+ph*6.);
  float R=.014*smoothstep(0.,.25,sin(3.14159*k)); return R<.006?1e3:length(uv-vec2(X,y))-R;
}
void main(){
  vec2 px=gl_FragCoord.xy, uv=(2.*px-res)/res.y; float cell=res.y/78.;
  float sw=.25*sin(W(1));
  vec3 ro=vec3(-.9+sw,4.4,9.6), ta=vec3(.02,.60,-.5);
  vec3 f=normalize(ta-ro), r=normalize(cross(f,vec3(0,1,0))), u=cross(r,f), rd=normalize(uv.x*r+uv.y*u+3.8*f);
  float tw=-ro.y/rd.y; vec3 w=ro+rd*tw;
  // The opaque water hides everything below the pool surface.
  float end=length(w.xz)<4.3?min(tw,17.5):17.5;
  vec4 mesh=texelFetch(animal,ivec2(px),0);
  float material=floor(mesh.w/100.);
  float depth=mesh.w-material*100.;
  bool covered=material>0.&&depth<end;
  vec2 h=march(ro,rd,covered?depth:end,200);
  bool onMesh=covered&&h.x<0.;
  if(onMesh) h=vec2(depth,material);
  float t=h.x<0.?40.:h.x; vec3 c,n=vec3(0,0,1); float id=0.;
  if((h.x<0.||t>17.5)&&end==17.5){
    c=PEACH; float d=length(uv-vec2(.12,.60)); c=mix(c,CORAL,step(d,.56)*dots(px,clamp(.55+uv.y*.55,0.,1.)*.95,cell*1.15));
    id=30.; t=40.;
  } else if(tw>0.&&tw<t&&length(w.xz)<4.3){
    float d=min(min(herd(w).x,tray(w).x),ell(w-P0-vec3(-.7,-.18,-.14),vec3(1.05,.68,.74))), e=rocks(w,3.75,19.,.55,1.);
    c=CORAL; 
    float sh=shadow(w+vec3(0,.02,0),L);
    c=mix(c,vec3(.96,.45,.32),dots(px,clamp(1.-sh,0.,1.)*.95,cell));
    float wob=.03*sin(w.x*4.+W(1))+.03*sin(w.z*5.-W(1));
    float g=min(d,e*1.25)+wob; float k=g*3.2-time/T*1.; float line=abs(fract(k)-.5);
    float fade=exp(-g*2.6);
    c=mix(c,CREAM,step(line,.16*fade+.012)*step(.02,g)*step(g,.95));
    c=mix(c,CREAM,step(d,.075));
    // Short glints.
    vec2 q=w.xz*vec2(1.1,3.2); vec2 ce=floor(q); vec2 fr=fract(q)-.5; float hh=hash(vec3(ce,3.));
    if(hh>.80&&g>.9) c=mix(c,CREAM,step(length(vec2(max(abs(fr.x)-.22-.1*sin(W(1)+hh*40.),0.)/1.1,fr.y/3.2)),.032));
    id=20.; t=tw; n=vec3(0,1,0);
  } else {
    vec3 p=ro+rd*t; float m=h.y; n=onMesh?mesh.xyz:normal(p); id=m;
    if(m==12.) c=code(p); else {
      vec3 a,b; paint(m,a,b);
      if(m==11.&&n.y>.8){ vec3 q=laptop(p); vec2 k=vec2(q.x+.30,q.z+.42)/vec2(.42,.84); // The keys.
        if(k.x>0.&&k.x<1.&&k.y>0.&&k.y<1.){ vec2 g=abs(fract(k*vec2(4.,9.))-.5); if(max(g.x,g.y)<.34) a=b=vec3(.30,.32,.41); } }
      if(m==8.&&abs(p.x+3.9)<.8&&abs(p.z+3.9)<.8) id=8.5;
      float light=m==9.?.9:max(dot(n,L),0.);
      // The ink ramp is solid below its first threshold.
      float v=0.;
      if(light>(m<1.5?.42:.12)&&m!=2.&&m!=7.&&m!=13.&&m!=15.&&m!=16.&&m!=17.)
        v=light*shadow(p+n*.012,L);
      if(m<1.5) v=smoothstep(.42,1.05,v)*.9; else v=smoothstep(.12,.58,v);
      float k=1.-v; // How much shadow.
      float in_dots=k<.04?0.:k>.93?1.:dots(px,.12+.9*k,m<1.5||m==3.||m==6.||m==5.?cell*.72:cell);
      c=mix(a,b,in_dots);
      vec3 hv=normalize(L-rd); if((m==3.||m==6.)&&pow(max(dot(n,hv),0.),90.)>.45) c=CREAM;
    }
  }
  float st=1e3; st=min(st,puff(uv,-.34,.0)); st=min(st,puff(uv,-.43,.37)); st=min(st,puff(uv,.22,.62)); st=min(st,puff(uv,.32,.15)); st=min(st,puff(uv,.72,.48)); st=min(st,puff(uv,-.12,.8));
  if(id!=30.&&id!=9.&&id!=8.&&id!=20.) st=1e3;
  color=vec4(c,st); info=vec4(n,id*100.+min(t,49.));
}
