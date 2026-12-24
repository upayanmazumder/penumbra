// A soft glow that swells and fades every 4 seconds without audio.
fn effect(px: vec2<f32>) -> vec4<f32> {
  let k = 0.5 + 0.5 * sin(p.time * 6.2831853 / 4.0);
  let d = edge_distance(px);
  let reach = max(p.spread * (0.6 + 0.4 * k), 1.0);
  let a = (1.0 - smoothstep(p.thickness * 0.5, p.thickness * 0.5 + reach, d)) * (0.55 + 0.45 * k);
  return vec4<f32>(palette_at(px) * a, a);
}
