// The palette as a slow diagonal gradient. It shows while nothing plays and brightens with the beat.

@fragment
fn cover_fs(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = frag.xy / max(c.resolution, vec2<f32>(1.0));
  // Drift the gradient back and forth over 24 s.
  let drift = 0.12 * sin(6.2831853 * c.time / 24.0);
  let t = clamp(0.5 * (uv.x + uv.y) + drift, 0.0, 1.0);
  let color = mix(c.primary.rgb, c.secondary.rgb, smoothstep(0.0, 1.0, t));
  // Keep the gradient dim so that the white text stays readable.
  let level = 0.45 + 0.2 * c.beat;
  return vec4<f32>(color * level, 1.0);
}
