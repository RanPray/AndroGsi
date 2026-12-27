// The copy of a whole picture: the ROM's screen into the frame, and the frame to the phone's screen.
struct Pass { dir: vec2<f32>, srgb: f32, _pad: f32 };
@group(0) @binding(0) var<uniform> u: Pass;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct VOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
  let x = f32((vi << 1u) & 2u);
  let y = f32(vi & 2u);
  var o: VOut;
  o.pos = vec4(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
  o.uv = vec2(x, y);
  return o;
}

// Copy; when the target stores sRGB, undo the encoding the hardware will apply.
@fragment
fn fs_copy(v: VOut) -> @location(0) vec4<f32> {
  let c = textureSampleLevel(src, samp, v.uv, 0.0);
  if (u.srgb > 0.5) { return vec4(pow(c.rgb, vec3(2.2)), c.a); }
  return c;
}
