// The window: the picture scaled to its rectangle (mode 0), the backdrop
// beside it when the shapes differ (mode 2), and the interface's cards over
// them (mode 1, premultiplied).
in vec2 uv;
out vec4 o;
layout(binding = 0) uniform sampler2D tex;
layout(binding = 1) uniform sampler2D blurred; // the picture, blurred wide
uniform int u_mode;
uniform float u_alpha;  // mode 1: how far the card has faded in
uniform float u_dither; // mode 0 and 2: 1 dithers the 8-bit output
uniform vec2 u_out;     // mode 0: the rectangle's size in screen pixels
uniform vec4 u_pic;     // mode 2: the picture's rectangle on this quad (uv: x, y, w, h)

// Interleaved gradient noise (Jimenez): half a step of an 8-bit display
// either way, so slow gradients don't band.
vec3 dithered(vec3 c) {
    float n = fract(52.9829189 * fract(dot(floor(gl_FragCoord.xy), vec2(0.06711056, 0.00583715))));
    return c + u_dither * (n - 0.5) / 255.0;
}

// Catmull-Rom from nine bilinear taps, held within the four nearest pixels'
// range so that bright lines don't get dark rims.
vec3 enlarge(vec2 at) {
    vec2 size = vec2(textureSize(tex, 0));
    vec2 p = at * size, c = floor(p - 0.5) + 0.5, f = p - c;
    vec2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f)), w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    vec2 w2 = f * (0.5 + f * (2.0 - 1.5 * f)), w3 = f * f * (-0.5 + 0.5 * f);
    vec2 w12 = w1 + w2;
    vec2 t0 = (c - 1.0) / size, t12 = (c + w2 / w12) / size, t3 = (c + 2.0) / size;
    vec3 s = (texture(tex, vec2(t0.x, t0.y)).rgb * w0.x + texture(tex, vec2(t12.x, t0.y)).rgb * w12.x + texture(tex, vec2(t3.x, t0.y)).rgb * w3.x) * w0.y
           + (texture(tex, vec2(t0.x, t12.y)).rgb * w0.x + texture(tex, vec2(t12.x, t12.y)).rgb * w12.x + texture(tex, vec2(t3.x, t12.y)).rgb * w3.x) * w12.y
           + (texture(tex, vec2(t0.x, t3.y)).rgb * w0.x + texture(tex, vec2(t12.x, t3.y)).rgb * w12.x + texture(tex, vec2(t3.x, t3.y)).rgb * w3.x) * w3.y;
    ivec2 i = ivec2(c - 0.5), m = textureSize(tex, 0) - 1;
    vec3 a = texelFetch(tex, clamp(i, ivec2(0), m), 0).rgb, b = texelFetch(tex, clamp(i + ivec2(1, 0), ivec2(0), m), 0).rgb;
    vec3 d = texelFetch(tex, clamp(i + ivec2(0, 1), ivec2(0), m), 0).rgb, e = texelFetch(tex, clamp(i + 1, ivec2(0), m), 0).rgb;
    return clamp(s, min(min(a, b), min(d, e)), max(max(a, b), max(d, e)));
}

// A picture larger than its rectangle: the mean over each screen pixel.
vec3 shrink(vec2 at) {
    vec2 px = 1.0 / u_out;
    vec3 s = vec3(0.0);
    for (int j = 0; j < 4; j++)
        for (int i = 0; i < 4; i++) s += texture(tex, at + (vec2(i, j) - 1.5) * 0.25 * px).rgb;
    return s / 16.0;
}

void main() {
    if (u_mode == 1) {
        o = texture(tex, uv) * u_alpha;
    } else if (u_mode == 0) {
        vec2 k = u_out / vec2(textureSize(tex, 0));
        // classic (undithered) as it was: bilinear
        vec3 c = u_dither == 0.0 ? texture(tex, uv).rgb : k.x > 1.001 ? enlarge(uv) : k.x < 0.999 ? shrink(uv) : texture(tex, uv).rgb;
        o = vec4(dithered(c), 1.0);
    } else {
        // the light of the picture's edge on the wall beside it: mirrored
        // there, far out of focus, falling off
        vec2 q = (uv - u_pic.xy) / u_pic.zw;
        vec2 past = max(max(-q, q - 1.0), 0.0) * u_pic.zw / max(1.0 - u_pic.zw, 1e-3) * 2.0;
        float d = clamp(max(past.x, past.y), 0.0, 1.0);
        vec3 c = texture(blurred, 1.0 - abs(1.0 - mod(q, 2.0))).rgb;
        o = vec4(dithered(c * mix(0.5, 0.08, d * (2.0 - d))), 1.0);
    }
}
