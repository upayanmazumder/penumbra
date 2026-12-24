
// penumbra postlude. See docs/spec/effects.md.

override PENUMBRA_UNPREMULTIPLY: bool = false;

@fragment
fn penumbra_fs(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
  let px = frag.xy + p.origin;
  let c = effect(px);
  let f = glow_falloff(edge_distance(px));
  var rgb = c.rgb * p.brightness + p.flash.rgb * f;
  var a = c.a + p.flash.a * f;
  rgb = clamp(rgb * p.opacity, vec3<f32>(0.0), vec3<f32>(1.0));
  a = clamp(a * p.opacity, 0.0, 1.0);
  if (PENUMBRA_UNPREMULTIPLY) {
    if (a > 0.0) {
      rgb = min(rgb / a, vec3<f32>(1.0));
    } else {
      rgb = vec3<f32>(0.0);
    }
  }
  return vec4<f32>(rgb, a);
}
