struct Draw {
    mvp: mat4x4<f32>,
    color: vec4<f32>,
}
var<immediate> draw: Draw;

const corners = array<vec3<f32>, 8>(
    vec3(-0.5, -0.5, -0.5), vec3( 0.5, -0.5, -0.5),
    vec3( 0.5,  0.5, -0.5), vec3(-0.5,  0.5, -0.5),
    vec3(-0.5, -0.5,  0.5), vec3( 0.5, -0.5,  0.5),
    vec3( 0.5,  0.5,  0.5), vec3(-0.5,  0.5,  0.5),
);
const edges = array<u32, 24>(0,1, 1,2, 2,3, 3,0, 4,5, 5,6, 6,7, 7,4, 0,4, 1,5, 2,6, 3,7);

@vertex fn vertex_main(@builtin(vertex_index) n: u32) -> @builtin(position) vec4<f32> {
    return draw.mvp * vec4(corners[edges[n]], 1.0);
}
@fragment fn fragment_main() -> @location(0) vec4<f32> {
    return draw.color;
}
