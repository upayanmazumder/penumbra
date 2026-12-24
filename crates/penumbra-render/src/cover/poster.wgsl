// The cover posterized to 4 levels per channel. The title is drawn on top.

@fragment
fn cover_fs(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
  let px = frag.xy;
  let uv = box_uv(px);
  if (!in_box(uv)) {
    return vec4<f32>(background(), 1.0);
  }
  let srgb = pow(art_at(uv, 1.0), vec3<f32>(1.0 / 2.2));
  let levels = round(srgb * 3.0) / 3.0;
  // Darken the bottom of the cover so that the title stays readable.
  let shade = mix(1.0, 0.3, smoothstep(0.6, 1.0, uv.y));
  return vec4<f32>(pow(levels, vec3<f32>(2.2)) * shade, 1.0);
}
