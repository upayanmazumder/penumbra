// penumbra prelude. See docs/spec/effects.md.

struct Penumbra {
  resolution: vec2<f32>,
  origin: vec2<f32>,
  time: f32,
  beat: f32,
  level: f32,
  opacity: f32,
  thickness: f32,
  spread: f32,
  corner_radius: f32,
  brightness: f32,
  color_a: vec4<f32>,
  color_b: vec4<f32>,
  flash: vec4<f32>,
  params: vec4<f32>,
  spectrum: array<vec4<f32>, 8>,
};

@group(0) @binding(0) var<uniform> p: Penumbra;

@vertex
fn penumbra_vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
  return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

fn edge_distance(px: vec2<f32>) -> f32 {
  let half = p.resolution * 0.5;
  let r = clamp(p.corner_radius, 0.0, min(half.x, half.y));
  let q = abs(px - half) - (half - vec2<f32>(r));
  let outside = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
  return max(-outside, 0.0);
}

// 1 inside the rounded screen border and 0 outside, with one px of antialiasing.
fn edge_mask(px: vec2<f32>) -> f32 {
  let half = p.resolution * 0.5;
  let r = clamp(p.corner_radius, 0.0, min(half.x, half.y));
  let q = abs(px - half) - (half - vec2<f32>(r));
  let outside = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
  return 1.0 - smoothstep(-0.5, 0.5, outside);
}

fn glow_falloff(d: f32) -> f32 {
  let reach = p.spread * (1.0 + 0.6 * p.beat);
  if (d <= p.thickness) {
    return 1.0;
  }
  if (reach <= 0.0) {
    return 0.0;
  }
  return 1.0 - smoothstep(p.thickness, p.thickness + reach, d);
}

fn palette_at(px: vec2<f32>) -> vec3<f32> {
  if (p.params.x < 0.5) {
    return p.color_a.rgb;
  }
  let v = px - p.resolution * 0.5;
  let turns = atan2(v.y, v.x) / 6.2831853 + p.time * p.params.y;
  let t = 0.5 + 0.5 * cos(turns * 6.2831853);
  return mix(p.color_b.rgb, p.color_a.rgb, t);
}

fn band(i: u32) -> f32 {
  let k = min(i, 31u);
  return p.spectrum[k / 4u][k % 4u];
}

// End of the penumbra prelude.
