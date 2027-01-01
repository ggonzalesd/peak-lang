// node render.js <width> <height> <folder> <number of frames, or "#5" for only the frame 5>
// scene.glsl paints each object and its depth, and lines.glsl draws the ink lines over it.
const { spawn } = require("child_process"), fs = require("fs"), http = require("http"), path = require("path");
const [, , W, H, out, list] = process.argv, D = __dirname;
const total = 48, frames = list.includes(",") || list.startsWith("#") ? list.replace("#", "").split(",").map(Number) : [...Array(+list).keys()];
fs.mkdirSync(out, { recursive: true });
const page = `<canvas id=c width=${W} height=${H}></canvas><script>(async()=>{
const say=m=>fetch('/log',{method:'POST',body:String(m)});
try{const gl=c.getContext('webgl2',{preserveDrawingBuffer:true});const x=gl.getExtension('WEBGL_debug_renderer_info');await say(gl.getParameter(x?x.UNMASKED_RENDERER_WEBGL:gl.RENDERER));
const get=async n=>(await fetch('/'+n)).text();if(!gl.getExtension('EXT_color_buffer_float'))throw 'no float textures';
const mk=(t,s)=>{const o=gl.createShader(t);gl.shaderSource(o,s);gl.compileShader(o);if(!gl.getShaderParameter(o,gl.COMPILE_STATUS))throw gl.getShaderInfoLog(o);return o};
const vs='#version 300 es\\nvoid main(){vec2 v=vec2(gl_VertexID==1?3:-1,gl_VertexID==2?3:-1);gl_Position=vec4(v,0,1);}';
const prog=s=>{const p=gl.createProgram();gl.attachShader(p,mk(gl.VERTEX_SHADER,vs));gl.attachShader(p,mk(gl.FRAGMENT_SHADER,s));gl.linkProgram(p);if(!gl.getProgramParameter(p,gl.LINK_STATUS))throw gl.getProgramInfoLog(p);gl.useProgram(p);gl.uniform2f(gl.getUniformLocation(p,'res'),${W},${H});return p};
const scene=prog(await get('scene')),lines=prog(await get('lines'));
gl.uniform1i(gl.getUniformLocation(lines,'paint'),0);gl.uniform1i(gl.getUniformLocation(lines,'info'),1);
const fb=gl.createFramebuffer();gl.bindFramebuffer(gl.FRAMEBUFFER,fb);[0,1].forEach(i=>{gl.activeTexture(gl.TEXTURE0+i);gl.bindTexture(gl.TEXTURE_2D,gl.createTexture());gl.texStorage2D(gl.TEXTURE_2D,1,gl.RGBA32F,${W},${H});gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.NEAREST);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.NEAREST);gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0+i,gl.TEXTURE_2D,gl.getParameter(gl.TEXTURE_BINDING_2D),0)});
gl.drawBuffers([gl.COLOR_ATTACHMENT0,gl.COLOR_ATTACHMENT1]);const u=gl.getUniformLocation(scene,'time');const px=new Float32Array(4);
for(const f of ${JSON.stringify(frames)}){gl.bindFramebuffer(gl.FRAMEBUFFER,fb);gl.useProgram(scene);gl.uniform1f(u,f*4/${total});gl.enable(gl.SCISSOR_TEST);for(let y=0;y<${H};y+=120)for(let q=0;q<${W};q+=240){gl.scissor(q,y,240,120);gl.drawArrays(gl.TRIANGLES,0,3);gl.readPixels(q,y,1,1,gl.RGBA,gl.FLOAT,px);}
gl.disable(gl.SCISSOR_TEST);gl.bindFramebuffer(gl.FRAMEBUFFER,null);gl.useProgram(lines);gl.drawArrays(gl.TRIANGLES,0,3);
const b=await new Promise(r=>c.toBlob(r,'image/png'));await fetch('/frame?'+f,{method:'POST',body:b});}
}catch(e){await say('ERROR '+e)}fetch('/end',{method:'POST'})})()</script>`;
let browser; const begin = Date.now();
const server = http.createServer((q, r) => {
  if (q.method === "GET") return r.end(/^\/(scene|lines)$/.test(q.url) ? fs.readFileSync(D + q.url + ".glsl") : (r.setHeader("content-type", "text/html"), page));
  const parts = []; q.on("data", d => parts.push(d)).on("end", () => {
    const b = Buffer.concat(parts); r.end();
    if (q.url === "/log") console.log(b.toString().slice(0, 1500));
    else if (q.url === "/end") { console.log("seconds", (Date.now() - begin) / 1000); browser.kill(); server.close(); process.exit(); }
    else fs.writeFileSync(path.join(out, q.url.split("?")[1].padStart(3, "0") + ".png"), b);
  });
}).listen(0, "127.0.0.1", () => {
  browser = spawn("chromium", ["--headless=new", "--no-first-run", "--user-data-dir=" + path.join(out, "profile"), "--ignore-gpu-blocklist", "--enable-gpu", "--use-angle=" + (process.env.ANGLE || "gl-egl"), "http://127.0.0.1:" + server.address().port + "/"], { stdio: "ignore" });
});
