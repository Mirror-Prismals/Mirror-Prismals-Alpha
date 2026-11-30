#version 300 es
precision highp float;
precision highp int;
// Ported Cardinal water optics; continuous geometry, no cell slope IDs.
layout(std140) uniform WaterUniforms {
 mat4 view; mat4 projection; vec4 camera_time; vec4 resolution_murkiness; vec4 light_sky;
 vec4 sky_top_neutral; vec4 sky_bottom_reflection; vec4 up_ripple_count;
 vec4 tangent_u; vec4 tangent_v; vec4 micro_phase; vec4 chart_origin; vec4 ripples[64];
} u;
layout(location=0) in vec4 in_position;
layout(location=1) in vec4 in_shading_normal;
layout(location=2) in vec4 in_geometric_normal;
layout(location=3) in vec4 in_axis_normal;
layout(location=4) in vec4 in_uv_flow;
layout(location=5) in vec4 in_depth_class_flags;
 out vec3 v_position;  out vec3 v_shading_normal;
 out vec3 v_geometric_normal;  out vec3 v_axis_normal;
 out vec4 v_uv_flow;  out vec2 v_depth;  flat out vec2 v_class_flags;
out float v_roof_cover;
void main(){
 v_roof_cover=in_shading_normal.w;
 // Physical surface geometry is supplied by the mesh. Sub-metre optical
 // waves belong in the fragment stage; this grid is too coarse to displace them.
 vec3 position=in_position.xyz;vec3 normal=normalize(in_shading_normal.xyz);vec3 geometric=normalize(in_geometric_normal.xyz);
 gl_Position=u.projection*u.view*vec4(position,1.0);v_position=position;v_shading_normal=normal;v_geometric_normal=geometric;
 v_axis_normal=normalize(in_axis_normal.xyz);v_uv_flow=in_uv_flow;v_depth=in_depth_class_flags.xy;v_class_flags=in_depth_class_flags.zw;
}
