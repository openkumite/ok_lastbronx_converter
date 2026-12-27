"use strict";
// A viewer for the GLB files this converter writes: one joint per vertex, unlit cut-out textures, linear keys.
// Each GLB also comes in a script, because pages opened from a file may not fetch.
const waiting = new Map();
window.glb = (name, data) => waiting.get(name)?.(data);
function loadGlb(name) {
  return new Promise((resolve, reject) => {
    const script = document.createElement("script");
    waiting.set(name, data => resolve(Uint8Array.from(atob(data), c => c.charCodeAt(0)).buffer));
    script.onload = script.onerror = () => { script.remove(); waiting.delete(name); reject(new Error("Missing " + name + ".js")); };
    script.src = name + ".js";
    document.head.append(script);
  });
}

const mat = {
  mul(a, b) {
    const o = new Float32Array(16);
    for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++)
      o[c*4+r] = a[r]*b[c*4] + a[4+r]*b[c*4+1] + a[8+r]*b[c*4+2] + a[12+r]*b[c*4+3];
    return o;
  },
  trs([x,y,z], [a,b,c,d], [i,j,k]) {
    return new Float32Array([
      (1-2*(b*b+c*c))*i, 2*(a*b+c*d)*i, 2*(a*c-b*d)*i, 0,
      2*(a*b-c*d)*j, (1-2*(a*a+c*c))*j, 2*(b*c+a*d)*j, 0,
      2*(a*c+b*d)*k, 2*(b*c-a*d)*k, (1-2*(a*a+b*b))*k, 0, x, y, z, 1]);
  },
  perspective(fov, aspect, near, far) {
    const f = 1/Math.tan(fov/2);
    return new Float32Array([f/aspect,0,0,0, 0,f,0,0, 0,0,(far+near)/(near-far),-1, 0,0,2*far*near/(near-far),0]);
  }
};

class Viewer {
  constructor(canvas) {
    this.canvas = canvas;
    const gl = this.gl = canvas.getContext("webgl2", {antialias:true, preserveDrawingBuffer:true});
    if (!gl) throw new Error("This browser has no WebGL 2");
    const shader = (type, text) => {
      const s = gl.createShader(type);
      gl.shaderSource(s, "#version 300 es\n" + text);
      gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
      return s;
    };
    const p = this.program = gl.createProgram();
    gl.attachShader(p, shader(gl.VERTEX_SHADER, "layout(location=0) in vec3 p; layout(location=1) in vec2 t; layout(location=2) in uint j; uniform mat4 m; uniform mat4 b[24]; out vec2 uv; void main(){uv=t; gl_Position=m*b[j]*vec4(p,1.);}"));
    gl.attachShader(p, shader(gl.FRAGMENT_SHADER, "precision highp float; in vec2 uv; uniform sampler2D s; out vec4 c; void main(){c=texture(s,uv); if(c.a<.5) discard; c.a=1.;}"));
    gl.linkProgram(p);
    this.matrix = gl.getUniformLocation(p, "m");
    this.bones = gl.getUniformLocation(p, "b");
    // Meshes without joints follow the first matrix.
    gl.vertexAttribI4ui(2, 0, 0, 0, 0);
    this.grid = this.lines();
    this.time = 0; this.speed = 1; this.playing = true; this.loop = true; this.follow = true;
    this.controls();
    this.last = performance.now();
    const tick = now => {
      const dt = Math.min(0.1, (now - this.last)/1000);
      this.last = now;
      if (this.model && canvas.offsetParent) { this.step(dt); this.draw(); }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }

  lines() {
    const gl = this.gl, v = [];
    for (let i = -10; i <= 10; i++) v.push(i,0,-10, i,0,10, -10,0,i, 10,0,i);
    const vao = this.array(new Float32Array(v), 3);
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([68,82,90,255]));
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    return {vao, texture, count:v.length/3};
  }
  array(pos, size, uv, joints) {
    const gl = this.gl, vao = gl.createVertexArray();
    gl.bindVertexArray(vao);
    for (const [i, data, n] of [[0,pos,size],[1,uv,2]]) if (data) {
      gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
      gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
      gl.enableVertexAttribArray(i);
      gl.vertexAttribPointer(i, n, gl.FLOAT, false, 0, 0);
    }
    if (joints) {
      gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
      gl.bufferData(gl.ARRAY_BUFFER, joints, gl.STATIC_DRAW);
      gl.enableVertexAttribArray(2);
      gl.vertexAttribIPointer(2, 1, gl.UNSIGNED_BYTE, 4, 0);
    }
    return vao;
  }

  async parse(buffer) {
    const gl = this.gl, head = new DataView(buffer), size = head.getUint32(12, true);
    const g = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, 20, size)));
    const base = 28 + size;
    const read = i => {
      const a = g.accessors[i], v = g.bufferViews[a.bufferView], n = a.count * {SCALAR:1,VEC2:2,VEC3:3,VEC4:4,MAT4:16}[a.type];
      return new ({5121:Uint8Array,5122:Int16Array}[a.componentType] || Float32Array)(buffer, base + v.byteOffset, n);
    };
    const textures = await Promise.all(g.textures.map(async t => {
      const v = g.bufferViews[g.images[t.source].bufferView];
      const im = await createImageBitmap(new Blob([new Uint8Array(buffer, base + v.byteOffset, v.byteLength)], {type:"image/png"}), {premultiplyAlpha:"none", colorSpaceConversion:"none"});
      const texture = gl.createTexture(), wrap = g.samplers[t.sampler].wrapS;
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, im);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, wrap);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, wrap);
      return texture;
    }));
    const meshes = g.meshes.map(m => m.primitives.map(p => {
      const material = g.materials[p.material];
      const pos = read(p.attributes.POSITION);
      return {vao:this.array(pos, 3, read(p.attributes.TEXCOORD_0), p.attributes.JOINTS_0 && read(p.attributes.JOINTS_0)), count:pos.length/3, double:material.doubleSided,
        texture:textures[material.pbrMetallicRoughness.baseColorTexture.index]};
    }));
    const clips = new Map((g.animations || []).map(a => [a.name, a]));
    const skins = (g.skins || []).map(s => ({joints:s.joints, inverse:read(s.inverseBindMatrices)}));
    return {g, read, skins, textures, meshes, clips, rest:g.nodes.map(n => ({t:n.translation||[0,0,0], r:n.rotation||[0,0,0,1], s:n.scale||[1,1,1]}))};
  }

  async load(name, arena) {
    const turn = this.turn = (this.turn || 0) + 1;
    const model = await this.parse(await loadGlb(name));
    // A later click wins.
    if (turn !== this.turn) { this.free(model); return false; }
    this.free(this.model);
    this.model = model;
    if (this.arena !== arena) { this.arena = arena; this.reset(); }
    this.clip = null;
    this.filter(this.smooth);
    return true;
  }
  free(model) {
    if (!model) return;
    for (const t of model.textures) this.gl.deleteTexture(t);
    for (const p of model.meshes.flat()) {
      this.gl.bindVertexArray(p.vao);
      for (const i of [0,1,2]) this.gl.deleteBuffer(this.gl.getVertexAttrib(i, this.gl.VERTEX_ATTRIB_ARRAY_BUFFER_BINDING));
      this.gl.deleteVertexArray(p.vao);
    }
  }
  filter(smooth) {
    const gl = this.gl;
    this.smooth = smooth;
    for (const t of this.model?.textures || []) {
      gl.bindTexture(gl.TEXTURE_2D, t);
      for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, smooth ? gl.LINEAR : gl.NEAREST);
    }
  }
  play(name) {
    const {read, clips} = this.model, a = clips.get(name);
    this.clip = {name, tracks:a.channels.map(c => {
      const s = a.samplers[c.sampler];
      return {node:c.target.node, path:c.target.path === "rotation" ? "r" : "t", keys:read(s.output)};
    })};
    this.frames = Math.max(...a.samplers.map(s => this.model.g.accessors[s.input].count));
    this.time = 0;
    this.ended = false;
  }
  step(dt) {
    if (!this.clip || !this.playing) return;
    this.time += dt * 60 * this.speed;
    const end = Math.max(1, this.frames - 1);
    if (this.time > end) {
      if (this.loop) this.time %= end;
      else { this.time = end; if (!this.ended) { this.ended = true; this.onend?.(); } }
    }
  }
  pose() {
    const pose = this.model.rest.map(p => ({...p}));
    for (const {node, path, keys} of this.clip?.tracks || []) {
      const n = path === "r" ? 4 : 3, last = keys.length/n - 1;
      const t = Math.min(this.time, last), i = Math.floor(t), j = Math.min(i+1, last), f = t - i, out = [];
      for (let k = 0; k < n; k++) out.push(keys[i*n+k]*(1-f) + keys[j*n+k]*f);
      if (path === "r") { const l = Math.hypot(...out); for (let k = 0; k < 4; k++) out[k] /= l; }
      pose[node][path] = out;
    }
    return pose;
  }
  draw() {
    const gl = this.gl, c = this.canvas, ratio = Math.min(devicePixelRatio || 1, 2);
    const w = Math.round(c.clientWidth*ratio), h = Math.round(c.clientHeight*ratio);
    if (c.width !== w || c.height !== h) { c.width = w; c.height = h; }
    const pose = this.pose(), world = [];
    const walk = (i, parent) => {
      const m = world[i] = parent ? mat.mul(parent, mat.trs(pose[i].t, pose[i].r, pose[i].s)) : mat.trs(pose[i].t, pose[i].r, pose[i].s);
      for (const n of this.model.g.nodes[i].children || []) walk(n, m);
    };
    this.model.g.scenes[0].nodes.forEach(n => walk(n));
    const [x,y,z] = this.target, root = this.follow && !this.arena ? world[1] : null;
    const cy = Math.cos(this.yaw), sy = Math.sin(this.yaw), cp = Math.cos(this.pitch), sp = Math.sin(this.pitch);
    const tx = x + (root ? root[12] : 0), tz = z + (root ? root[14] : 0);
    const eye = [tx + sy*cp*this.distance, Math.max(0.05, y + sp*this.distance), tz + cy*cp*this.distance];
    const f = [eye[0]-tx, eye[1]-y, eye[2]-tz], fl = Math.hypot(...f), [fx,fy,fz] = f.map(v => v/fl);
    const rl = Math.hypot(fz, fx), rx = fz/rl, rz = -fx/rl;
    const ux = fy*rz, uy = fz*rx - fx*rz, uz = -fy*rx;
    this.axes = [[rx,0,rz],[ux,uy,uz]];
    const look = new Float32Array([rx,ux,fx,0, 0,uy,fy,0, rz,uz,fz,0,
      -(rx*eye[0]+rz*eye[2]), -(ux*eye[0]+uy*eye[1]+uz*eye[2]), -(fx*eye[0]+fy*eye[1]+fz*eye[2]), 1]);
    const camera = mat.mul(mat.perspective(this.arena ? 1 : 0.6, w/h, 0.05, 200), look);
    gl.viewport(0, 0, w, h);
    gl.clearColor(...(this.arena ? [0,0,0,1] : [0.115,0.15,0.17,1]));
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.enable(gl.DEPTH_TEST);
    gl.useProgram(this.program);
    gl.uniformMatrix4fv(this.matrix, false, camera);
    if (!this.arena) {
      gl.uniformMatrix4fv(this.bones, false, mat.trs([0,0,0],[0,0,0,1],[1,1,1]));
      gl.bindVertexArray(this.grid.vao);
      gl.bindTexture(gl.TEXTURE_2D, this.grid.texture);
      gl.drawArrays(gl.LINES, 0, this.grid.count);
    }
    this.model.g.nodes.forEach((n, i) => {
      if (n.mesh === undefined) return;
      const skin = this.model.skins[n.skin], bones = skin ? new Float32Array(skin.joints.length*16) : world[i];
      skin?.joints.forEach((j, k) => bones.set(mat.mul(world[j], skin.inverse.subarray(k*16, k*16+16)), k*16));
      gl.uniformMatrix4fv(this.bones, false, bones);
      for (const p of this.model.meshes[n.mesh]) {
        p.double ? gl.disable(gl.CULL_FACE) : gl.enable(gl.CULL_FACE);
        gl.bindVertexArray(p.vao);
        gl.bindTexture(gl.TEXTURE_2D, p.texture);
        gl.drawArrays(gl.TRIANGLES, 0, p.count);
      }
    });
    this.onframe?.();
  }
  reset() {
    this.yaw = this.arena ? 0 : 0.6;
    this.pitch = this.arena ? 0.06 : 0.1;
    this.distance = this.arena ? 6 : 4;
    this.target = [0, this.arena ? 1.4 : 0.9, 0];
  }
  controls() {
    const c = this.canvas, touches = new Map();
    let gap = 0;
    this.reset();
    const zoom = k => { this.distance = Math.min(this.arena ? 20 : 14, Math.max(0.6, this.distance * k)); };
    c.oncontextmenu = e => e.preventDefault();
    c.onpointerdown = e => { c.setPointerCapture(e.pointerId); touches.set(e.pointerId, e); gap = 0; };
    c.onlostpointercapture = e => touches.delete(e.pointerId);
    c.onpointermove = e => {
      const last = touches.get(e.pointerId);
      if (!last) return;
      touches.set(e.pointerId, e);
      if (touches.size === 2) {
        const [a, b] = [...touches.values()], d = Math.hypot(a.clientX-b.clientX, a.clientY-b.clientY);
        if (gap) zoom(gap/d);
        gap = d;
        return;
      }
      const dx = e.clientX - last.clientX, dy = e.clientY - last.clientY;
      if (e.buttons & 6 || e.shiftKey) {
        const k = this.distance / c.clientHeight * 0.7;
        this.target = this.target.map((v, i) => v + (this.axes[1][i]*dy - this.axes[0][i]*dx)*k);
        this.target[1] = Math.max(0, this.target[1]);
      } else {
        this.yaw -= dx*0.008;
        this.pitch = Math.min(1.5, Math.max(-1.2, this.pitch + dy*0.008));
      }
    };
    c.addEventListener("wheel", e => { e.preventDefault(); zoom(Math.exp(e.deltaY*0.0012)); }, {passive:false});
    c.ondblclick = () => this.reset();
  }
}
