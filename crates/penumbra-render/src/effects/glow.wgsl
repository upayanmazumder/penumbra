// The default edge glow: a crisp rim on the screen border and a soft haze inward.
fn effect(px: vec2<f32>) -> vec4<f32> {
  let d = edge_distance(px);
  let t = max(p.thickness, 1.0);
  let rim = 1.0 - smoothstep(t * 0.5, t, d);
  let reach = max(p.spread, 1.0) * (0.75 + 0.5 * p.beat);
  let x = clamp((d - t * 0.5) / reach, 0.0, 1.0);
  let fade = 1.0 - x;
  let haze = pow(fade, 2.5) * (0.2 + 0.3 * p.beat + 0.08 * p.level);
  let a = clamp(rim * (0.85 + 0.15 * p.beat) + haze * (1.0 - rim), 0.0, 1.0);
  // The outer half of the rim runs hot toward white.
  let hot = (1.0 - smoothstep(0.0, t * 0.5, d)) * 0.22;
  let color = mix(palette_at(px), vec3<f32>(1.0), hot);
  return vec4<f32>(color * a, a);
}
