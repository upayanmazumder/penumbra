// The default edge glow: a ribbon of light on the screen border with a soft haze inward.
// The colors and the ribbon swells travel counterclockwise around the border at
// `gradient_speed` turns per second. The beat makes the ribbon swell.

// The position along the border as an angle around the screen center, in -pi..pi.
// The angle is taken in a square space, so each edge covers a quarter turn. It has no seams in
// the corners.
fn glow_border_angle(px: vec2<f32>) -> f32 {
  let v = (px - p.resolution * 0.5) / max(p.resolution, vec2<f32>(1.0));
  return atan2(v.y, v.x);
}

// A smooth value in 0..1 that loops once around the border. Whole-number frequencies keep the
// wrap on the left edge invisible.
fn glow_wave(u: f32, t: f32) -> f32 {
  let n = 0.55 * sin(1.0 * u + 0.35 * t)
        + 0.35 * sin(2.0 * u - 0.50 * t + 1.3)
        + 0.25 * sin(3.0 * u + 0.65 * t + 2.1)
        + 0.08 * sin(5.0 * u - 0.90 * t + 4.0);
  return clamp(0.5 + 0.5 * n / 1.23, 0.0, 1.0);
}

// The two palette colors share the border. The blend zones between them are short.
fn glow_color(phase: f32) -> vec3<f32> {
  if (p.params.x < 0.5) {
    return p.color_a.rgb;
  }
  let t = smoothstep(-0.55, 0.55, cos(phase));
  return mix(p.color_b.rgb, p.color_a.rgb, t);
}

fn effect(px: vec2<f32>) -> vec4<f32> {
  let d = edge_distance(px);
  let base = max(p.thickness, 1.0);
  let reach = base + max(p.spread, 0.0);
  // The angle grows clockwise on screen, because y points down. Adding time to it moves the
  // pattern counterclockwise.
  let phase = glow_border_angle(px) + 6.2831853 * fract(p.time * p.params.y);
  let wave = glow_wave(phase, p.time);

  // Thin along most of the border, with a few wide swells. The beat and level widen it.
  let swell = pow(wave, 2.2);
  let pulse = 1.0 + 0.45 * p.beat + 0.2 * p.level;
  let width = min(max(base * mix(0.4, 4.0, swell) * pulse, 2.0), reach * 0.5);
  let soft = max(1.0, width * 0.25);
  let ribbon = 1.0 - smoothstep(width - soft, width + soft, d);

  // A bright bloom hugs the ribbon. A faint tail follows it and ends at thickness + spread.
  let past = max(d - width, 0.0);
  let x = clamp(past / max(reach - width, 1.0), 0.0, 1.0);
  let bloom = 0.65 * exp(-past / (0.6 * width + 2.0));
  let tail = 0.22 * exp(-past / max(0.28 * p.spread, 1.0));
  let strength = mix(0.7, 1.2, swell) * (0.7 + 0.7 * p.beat);
  let glow = min((bloom + tail) * strength, 1.0) * pow(1.0 - x, 1.5);

  let a = clamp(ribbon + glow * (1.0 - ribbon), 0.0, 1.0);
  return vec4<f32>(glow_color(phase) * a, a);
}
