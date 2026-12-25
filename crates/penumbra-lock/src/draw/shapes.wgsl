// Rounded rectangles and triangles for the lock UI.
//
// Each instance is one shape in physical px. kind 0 is a rounded rectangle with radius
// params.y. kind 1 is a triangle that points right. kind 2 is a triangle that points left.
// The output is premultiplied alpha.

struct Screen {
    size: vec2<f32>,
    pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> screen: Screen;

struct Shape {
    @location(0) rect: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) params: vec4<f32>,
};

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) params: vec4<f32>,
};

@vertex
fn shape_vs(@builtin(vertex_index) index: u32, shape: Shape) -> Varyings {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let corner = corners[index];
    // One extra px on each side leaves room for the antialiased edge.
    let local = corner * (shape.rect.zw + 2.0) - 1.0;
    let px = shape.rect.xy + local;
    var out: Varyings;
    out.position = vec4<f32>(px.x / screen.size.x * 2.0 - 1.0, 1.0 - px.y / screen.size.y * 2.0, 0.0, 1.0);
    out.local = local;
    out.size = shape.rect.zw;
    out.color = shape.color;
    out.params = shape.params;
    return out;
}

fn rounded_rect(p: vec2<f32>, size: vec2<f32>, radius: f32) -> f32 {
    let r = min(radius, 0.5 * min(size.x, size.y));
    let q = abs(p - 0.5 * size) - 0.5 * size + r;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn triangle(p: vec2<f32>, p0: vec2<f32>, p1: vec2<f32>, p2: vec2<f32>) -> f32 {
    let e0 = p1 - p0;
    let e1 = p2 - p1;
    let e2 = p0 - p2;
    let v0 = p - p0;
    let v1 = p - p1;
    let v2 = p - p2;
    let pq0 = v0 - e0 * clamp(dot(v0, e0) / dot(e0, e0), 0.0, 1.0);
    let pq1 = v1 - e1 * clamp(dot(v1, e1) / dot(e1, e1), 0.0, 1.0);
    let pq2 = v2 - e2 * clamp(dot(v2, e2) / dot(e2, e2), 0.0, 1.0);
    let s = sign(e0.x * e2.y - e0.y * e2.x);
    let d0 = vec2<f32>(dot(pq0, pq0), s * (v0.x * e0.y - v0.y * e0.x));
    let d1 = vec2<f32>(dot(pq1, pq1), s * (v1.x * e1.y - v1.y * e1.x));
    let d2 = vec2<f32>(dot(pq2, pq2), s * (v2.x * e2.y - v2.y * e2.x));
    let d = min(min(d0, d1), d2);
    return -sqrt(d.x) * sign(d.y);
}

@fragment
fn shape_fs(in: Varyings) -> @location(0) vec4<f32> {
    let w = in.size.x;
    let h = in.size.y;
    var d: f32;
    let kind = u32(in.params.x + 0.5);
    if kind == 1u {
        d = triangle(in.local, vec2<f32>(0.0, 0.0), vec2<f32>(w, 0.5 * h), vec2<f32>(0.0, h));
    } else if kind == 2u {
        d = triangle(in.local, vec2<f32>(w, 0.0), vec2<f32>(w, h), vec2<f32>(0.0, 0.5 * h));
    } else {
        d = rounded_rect(in.local, in.size, in.params.y);
    }
    let alpha = clamp(0.5 - d, 0.0, 1.0) * in.color.a;
    return vec4<f32>(in.color.rgb * alpha, alpha);
}
