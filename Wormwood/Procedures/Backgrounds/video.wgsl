// Editable Wormwood background. Coordinates: top-left UV, elapsed seconds, pixel resolution.
// Select a video in Background settings. The host decodes and loops it off the audio/render threads.
fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f{return video_at(uv);}

