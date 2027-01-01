import { animalPass, loadCapy, type Capy } from "./capy";
import capyVertex from "../../../../../../design/onsen/capy.vert.glsl?raw";
import capyFragment from "../../../../../../design/onsen/capy.frag.glsl?raw";
import scene from "../../../../../../design/onsen/scene.glsl?raw";
import lines from "../../../../../../design/onsen/lines.glsl?raw";

const vertex = `#version 300 es
void main() {
  vec2 v = vec2(gl_VertexID == 1 ? 3 : -1, gl_VertexID == 2 ? 3 : -1);
  gl_Position = vec4(v, 0, 1);
}`;

function program(gl: WebGL2RenderingContext, source: string, positions = vertex) {
  const result = gl.createProgram();
  for (const [type, code] of [[gl.VERTEX_SHADER, positions], [gl.FRAGMENT_SHADER, source]] as const) {
    const shader = gl.createShader(type);
    if (!shader) throw new Error("Cannot create shader");
    gl.shaderSource(shader, code);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
      throw new Error(gl.getShaderInfoLog(shader) ?? "Shader compilation failed");
    }
    gl.attachShader(result, shader);
    gl.deleteShader(shader);
  }
  gl.linkProgram(result);
  if (!gl.getProgramParameter(result, gl.LINK_STATUS)) {
    throw new Error(gl.getProgramInfoLog(result) ?? "Shader linking failed");
  }
  gl.useProgram(result);
  return result;
}

function renderer(gl: WebGL2RenderingContext, mesh: Capy) {
  const animal = animalPass(gl, program(gl, capyFragment, capyVertex), mesh);
  const paint = program(gl, scene);
  gl.uniform1i(gl.getUniformLocation(paint, "animal"), 2);
  const ink = program(gl, lines);
  gl.uniform1i(gl.getUniformLocation(ink, "info"), 1);
  gl.uniform1i(gl.getUniformLocation(ink, "floating"), 1);
  const ember = gl.getUniformLocation(ink, "ember");
  const buffer = gl.createFramebuffer();
  if (!buffer) throw new Error("Cannot allocate scene buffer");
  gl.bindFramebuffer(gl.FRAMEBUFFER, buffer);
  const attachments = [gl.COLOR_ATTACHMENT0, gl.COLOR_ATTACHMENT1];
  const textures = attachments.map((attachment, index) => {
    gl.activeTexture(gl.TEXTURE0 + index);
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    if (!texture) throw new Error("Cannot allocate texture");
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, attachment, gl.TEXTURE_2D,
      texture, 0);
    return texture;
  });
  gl.drawBuffers(attachments);
  let width = 0;
  function resize(size: number) {
    width = size;
    const height = size / 2;
    gl.canvas.width = width;
    gl.canvas.height = height;
    animal.resize(width, height);
    gl.viewport(0, 0, width, height);
    for (const pass of [paint, ink]) {
      gl.useProgram(pass);
      gl.uniform2f(gl.getUniformLocation(pass, "res"), width, height);
    }
    textures.forEach((texture, index) => {
      gl.activeTexture(gl.TEXTURE0 + index);
      gl.bindTexture(gl.TEXTURE_2D, texture);
      // Material IDs and depth share one channel and need full precision.
      const format = index === 0 ? gl.RGBA16F : gl.RGBA32F;
      gl.texImage2D(gl.TEXTURE_2D, 0, format, width, height, 0, gl.RGBA, gl.FLOAT, null);
    });
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) {
      throw new Error("Incomplete scene buffer");
    }
  }
  const time = gl.getUniformLocation(paint, "time");
  return (size: number, seconds: number, x: number, y: number) => {
    gl.bindFramebuffer(gl.FRAMEBUFFER, buffer);
    if (size !== width) resize(size);
    animal.draw(seconds, x, y);
    gl.bindFramebuffer(gl.FRAMEBUFFER, buffer);
    gl.useProgram(paint);
    gl.uniform1f(time, seconds);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.useProgram(ink);
    gl.uniform1i(ember, document.documentElement.dataset.theme === "ember" ? 1 : 0);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };
}

export async function mount(canvas: HTMLCanvasElement) {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const host = canvas.parentElement ?? canvas;
  let width = host.clientWidth;
  let limit = 480;
  const context = canvas.getContext("webgl2", { antialias: false, alpha: true });
  if (!context?.getExtension("EXT_color_buffer_float")) return;
  const gl = context;
  let mesh: Capy;
  try {
    mesh = await loadCapy();
  } catch (error) {
    console.error(error);
    return;
  }
  let draw: ReturnType<typeof renderer> | undefined;
  let fast = 0;
  let x = 0;
  let y = 0;
  let visible = false;
  let frame = 0;
  let last = 0;
  let elapsed = 0;

  // Keep at most one ray-marched frame in flight on slower GPUs.
  let pending: WebGLSync | null = null;
  function render(now: number) {
    if (pending) {
      if (gl.clientWaitSync(pending, 0, 0) === gl.TIMEOUT_EXPIRED) {
        frame = requestAnimationFrame(render);
        return;
      }
      gl.deleteSync(pending);
      pending = null;
    }
    if (now - last >= 1000 / 24 || reduced.matches || !last) {
      if (last && !reduced.matches) {
        const interval = now - last;
        fast = interval < 60 ? fast + 1 : 0;
        if (interval > 85) limit = Math.max(256, Math.floor(canvas.width * .75));
        if (fast >= 24) {
          limit = Math.min(960, limit + 96);
          fast = 0;
        }
      }
      elapsed += Math.min(now - last, 100);
      last = now;
      draw ??= renderer(gl, mesh);
      const size = 2 * Math.ceil(Math.min(width, limit) / 2);
      draw(size, elapsed / 1000, reduced.matches ? 0 : x, reduced.matches ? 0 : y);
      pending = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
      canvas.hidden = false;
    }
    if (!reduced.matches) frame = requestAnimationFrame(render);
  }
  function refresh() {
    cancelAnimationFrame(frame);
    last = 0;
    if (width && visible && !document.hidden && !gl.isContextLost()) frame = requestAnimationFrame(render);
  }
  canvas.addEventListener("pointermove", event => {
    x = 2 * event.offsetX / canvas.clientWidth - 1;
    y = 1 - 2 * event.offsetY / canvas.clientHeight;
  });
  canvas.addEventListener("pointerleave", () => { x = 0; y = 0; });
  canvas.addEventListener("webglcontextlost", event => {
    event.preventDefault();
    cancelAnimationFrame(frame);
    pending = null;
    canvas.hidden = true;
  });
  canvas.addEventListener("webglcontextrestored", () => {
    draw = undefined;
    refresh();
  });
  const observer = new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    refresh();
  });
  observer.observe(host);
  new ResizeObserver(() => {
    if (width === host.clientWidth) return;
    width = host.clientWidth;
    refresh();
  }).observe(host);
  new MutationObserver(refresh).observe(document.documentElement, { attributeFilter: ["data-theme"] });
  reduced.addEventListener("change", refresh);
  document.addEventListener("visibilitychange", refresh);
}
