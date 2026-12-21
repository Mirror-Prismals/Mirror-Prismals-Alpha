#version 450
struct SceneVertex { vec4 position; vec4 data; };
layout(set=0,binding=1,std430) readonly buffer SceneVertices { SceneVertex vertices[]; } scene;
layout(location=0) out vec4 data;
layout(location=2) out vec2 screen;
layout(location=1) flat out float material;
layout(location=3) out float viewDistance;
layout(location=4) out vec2 soilUV;
// BEGIN ADAPTIVE TERRAIN UV
vec2 terrainMaterialUV(float encoded){
 float packed=max(encoded-4096.0,0.0);float level=min(floor(packed/4194304.0),2.0);
 float code=mod(packed,4194304.0);float scale=level<0.5?128.0:(level<1.5?32.0:8.0);
 return vec2(mod(code,2048.0),floor(code/2048.0))/scale;
}
// END ADAPTIVE TERRAIN UV
layout(location=5) out vec4 lampClip;
void main() {
    SceneVertex vertex=scene.vertices[gl_VertexIndex];
    lampClip=vec4(vertex.position.xyw,float(gl_VertexIndex/3));
    screen=vertex.position.xy/vertex.position.w;
    viewDistance=vertex.position.w;gl_Position=vertex.position;
    gl_Position.y=-gl_Position.y;
    data=vertex.data;
    material=vertex.data.w;
    soilUV=terrainMaterialUV(vertex.data.w);
    if(vertex.data.w<=-4096.){float rockCode=-vertex.data.w-4096.;float tag=floor(rockCode/1048576.);rockCode=mod(rockCode,1048576.);soilUV=vec2(mod(rockCode,1024.),floor(rockCode/1024.))/64.;material=-4096.-tag;}
}
