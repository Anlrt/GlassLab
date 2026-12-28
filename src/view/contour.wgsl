// Shared by refractive surfaces and the ink they cover.
struct Part {
    rect: vec4f,
    corner: vec4f,
    flow: vec4f, // displacement in pixels, transverse projection in inverse pixels
}

// Undo the stretch, then the signed shear. Use the transpose of the full
// inverse Jacobian for the normal so the meniscus follows the moving rim.
fn contour(p: vec2f, part: Part) -> vec4f {
    let inv = mat2x2f(part.corner.yz, part.corner.zw);
    let unscaled = inv * (p - part.rect.xy);
    let t = dot(unscaled, part.flow.zw);
    let delta = unscaled - part.flow.xy * (t*t - 0.25);
    let r = part.corner.x;
    let corner = abs(delta) - part.rect.zw + r;
    let outer = max(corner, vec2f(0));
    let radial = length(outer);
    let axial = select(vec2f(0,1), vec2f(1,0), corner.x > corner.y);
    let local = select(axial, outer / max(radial, 0.0001), radial > 0.0001);
    let d = radial + min(0., max(corner.x, corner.y)) - r;
    let gradient = local * sign(delta);
    let normal = inv * (gradient - part.flow.zw * (2.*t*dot(gradient, part.flow.xy)));
    let metric = inverseSqrt(max(0.25, dot(normal,normal)));
    return vec4f(d * metric, normal * metric, max(1., r * metric));
}
