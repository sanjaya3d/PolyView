struct Globals {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    light_dir: vec4<f32>,
    light_color: vec4<f32>,
    ambient: vec4<f32>,
    // x: shading mode (0 solid, 1 wireframe, 2 solid + wire, 3 clay), y: exposure
    params: vec4<f32>,
    wire: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) bary: vec3<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) index: u32,
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) uv: vec2<f32>,
) -> VertexOut {
    var out: VertexOut;
    out.clip = globals.view_proj * vec4<f32>(pos, 1.0);
    out.world = pos;
    out.normal = normal;
    out.color = color;
    out.uv = uv;
    // Meshes are not indexed, so every three vertices make one triangle.
    var corners = array<vec3<f32>, 3>(
        vec3<f32>(1.0, 0.0, 0.0),
        vec3<f32>(0.0, 1.0, 0.0),
        vec3<f32>(0.0, 0.0, 1.0),
    );
    out.bary = corners[index % 3u];
    return out;
}

@fragment
fn fs_line(in: VertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let mode = globals.params.x;
    let texel = textureSample(tex, samp, in.uv);
    let width = fwidth(in.bary);
    let edges = smoothstep(vec3<f32>(0.0), width * 1.3, in.bary);
    let wire = 1.0 - min(min(edges.x, edges.y), edges.z);
    let wire_color = globals.wire.rgb;

    if (mode == 1.0) {
        if (wire < 0.3) {
            discard;
        }
        return vec4<f32>(wire_color, 1.0);
    }

    var base = in.color * texel.rgb;
    if (mode == 3.0) {
        base = vec3<f32>(0.76, 0.66, 0.59);
    } else if (texel.a < 0.1) {
        discard;
    }

    let to_eye = normalize(globals.eye.xyz - in.world);
    var n = normalize(in.normal);
    // Light both sides, so inside-out or open meshes do not look black.
    if (dot(n, to_eye) < 0.0) {
        n = -n;
    }
    let key = max(dot(n, globals.light_dir.xyz), 0.0);
    let fill = max(dot(n, to_eye), 0.0);
    var color = base * (globals.ambient.rgb + globals.light_color.rgb * key + 0.22 * fill);
    color = color * globals.params.y;
    if (mode == 2.0) {
        color = mix(color, wire_color, wire * 0.75);
    }
    return vec4<f32>(color, 1.0);
}
