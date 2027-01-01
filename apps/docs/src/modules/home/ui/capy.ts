import model from "../../../../../../design/onsen/capy.glb?url";

export async function loadCapy() {
  const response = await fetch(model);
  if (!response.ok) throw new Error("Cannot load capybara");
  const bytes = await response.arrayBuffer();
  const header = new DataView(bytes);
  const start = 28 + header.getUint32(12, true);
  const metadata = new TextDecoder().decode(new Uint8Array(bytes, 20, start - 28));
  const { bufferViews } = JSON.parse(metadata) as {
    bufferViews: { byteLength: number }[];
  };
  // capy.py writes interleaved positions, normals and part IDs followed by indices.
  const [vertices, indices] = bufferViews;
  return {
    vertices: new Uint8Array(bytes, start, vertices.byteLength),
    indices: new Uint16Array(bytes, start + vertices.byteLength, indices.byteLength / 2),
  };
}

export type Capy = Awaited<ReturnType<typeof loadCapy>>;

export function animalPass(gl: WebGL2RenderingContext, program: WebGLProgram, mesh: Capy) {
  const vao = gl.createVertexArray();
  const target = gl.createFramebuffer();
  const depth = gl.createRenderbuffer();
  const texture = gl.createTexture();
  if (!vao || !target || !depth || !texture) throw new Error("Cannot allocate animal pass");
  gl.bindVertexArray(vao);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, mesh.vertices, gl.STATIC_DRAW);
  const stride = 16;
  gl.vertexAttribPointer(0, 3, gl.SHORT, true, stride, 0);
  gl.vertexAttribPointer(1, 3, gl.BYTE, true, stride, 8);
  gl.vertexAttribPointer(2, 2, gl.UNSIGNED_BYTE, false, stride, 12);
  for (const index of [0, 1, 2]) gl.enableVertexAttribArray(index);
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, mesh.indices, gl.STATIC_DRAW);
  gl.bindVertexArray(null);
  gl.activeTexture(gl.TEXTURE2);
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.bindFramebuffer(gl.FRAMEBUFFER, target);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, texture, 0);
  gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, depth);
  const time = gl.getUniformLocation(program, "time");
  const pointer = gl.getUniformLocation(program, "pointer");
  return {
    resize(width: number, height: number) {
      gl.activeTexture(gl.TEXTURE2);
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, width, height, 0, gl.RGBA, gl.FLOAT, null);
      gl.bindRenderbuffer(gl.RENDERBUFFER, depth);
      gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT24, width, height);
    },
    draw(seconds: number, x: number, y: number) {
      gl.bindFramebuffer(gl.FRAMEBUFFER, target);
      gl.enable(gl.DEPTH_TEST);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      gl.useProgram(program);
      gl.uniform1f(time, seconds);
      gl.uniform2f(pointer, x, y);
      gl.bindVertexArray(vao);
      gl.drawElementsInstanced(gl.TRIANGLES, mesh.indices.length, gl.UNSIGNED_SHORT, 0, 4);
      gl.bindVertexArray(null);
      gl.disable(gl.DEPTH_TEST);
    },
  };
}
