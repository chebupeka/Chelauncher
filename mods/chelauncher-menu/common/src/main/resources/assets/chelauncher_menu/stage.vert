#version 150
in vec3 Position;
in vec4 TintAndType;
in vec2 UV;

uniform vec4 Frame;
uniform float Seconds;
uniform bool Island;
uniform bool Casting;
uniform bool Reflecting;
uniform int World;
uniform sampler2D Flow;
uniform sampler2D Waves;
uniform sampler2D Clips;

out vec3 vTint;
out vec3 vWorld;
out vec3 vLocal;
out float vAltitude;
out float vPhase;
out vec2 vUV;
flat out int kind;

mat2 rotation(float angle) {
    float c = cos(angle), s = sin(angle);
    return mat2(c, s, -s, c);
}

// The first row stores cycle rates. Three rows per control store its keyed 3x4 pose.
// Linear filtering interpolates adjacent Blender samples, including the last-to-first interval.
vec3 pose(int control, vec3 point) {
    vec2 grid = vec2(textureSize(Clips,0));
    float cycle = texelFetch(Clips, ivec2(control-1,0), 0).r;
    vec2 uv = vec2(fract(Seconds*cycle), float(1+3*(control-1))/grid.y) + .5/grid;
    vec4 p = vec4(point,1.);
    return vec3(dot(textureLod(Clips,uv,0.),p),
        dot(textureLod(Clips,uv+vec2(0.,1./grid.y),0.),p),
        dot(textureLod(Clips,uv+vec2(0.,2./grid.y),0.),p));
}

void main() {
    kind = int(TintAndType.a + .5);
    vTint = TintAndType.rgb / 255.;
    vUV = UV;
    vec3 p = Position;
    vLocal = Position;
    bool actor = (kind >= 6 && kind <= 9) || (kind >= 15 && kind <= 18);
    vPhase = 0.;
    if (kind == 19 || kind == 20) p = pose(int(TintAndType.r+.5), p);
    if (actor) {
        if (kind >= 15) {
            vec4 properties = texelFetch(Clips,ivec2(int(UV.x+.5)-1,0),0);
            vPhase = fract(Seconds*properties.r + properties.b);
        }
        p = pose(int(UV.x+.5), p);
        if (UV.y > .5) p = pose(int(UV.y+.5), p);
        if (kind == 16 || kind == 17) {
            vec3 center = pose(int(UV.x+.5), vec3(0.));
            if (UV.y > .5) center = pose(int(UV.y+.5), center);
            float extent = length(p-center) / length(Position);
            p = center + Position * extent;
            vUV = sign(Position.xy);
        }
    }
    if (kind == 17 && !Casting) {
        gl_Position = vec4(2.,2.,0.,1.);
        return;
    }
    if (Reflecting) {
        int root = int((UV.y > .5 ? UV.y : UV.x)+.5);
        float height = actor ? texelFetch(Clips,ivec2(root-1,0),0).a : 0.;
        if (height <= 0.) {
            gl_Position = vec4(2.,2.,0.,1.);
            return;
        }
        // Mirror the actor about the plane through the base of its own root.
        vec3 up = normalize(vec3(0.,World==3 ? 3.5 : 2.1,1.));
        vec3 pivot = pose(root, vec3(0.));
        vPhase = dot(p-pivot,up) + height;
        vWorld = p;
        p -= 2.*up*vPhase;
        gl_Position = vec4(Frame.xy + p.xy * Frame.zw, -p.z / 2048., 1.);
        return;
    }
    if (Casting) {
        float offset = actor ? texelFetch(Clips,ivec2(int(UV.x+.5)-1,0),0).g : 0.;
        p.xy += vec2(1.,-.64)*offset;
        vWorld = p;
        gl_Position = offset > 0. ? vec4(Frame.xy+p.xy*Frame.zw,0.,1.) : vec4(2.,2.,0.,1.);
        return;
    }
    if (World==7 && kind==11) {
        float plasma = textureLod(Flow, UV*vec2(.31,1.)+vec2(.016,-.217)*Seconds, 3.).g;
        float breathe = sin(Seconds*1.12 + UV.y*5.264);
        vec2 axis = vec2(1204.,24.);
        p.xz = axis+(p.xz-axis)*(.948+.146*plasma+.059*breathe);
    }
    else if (kind >= 10 && kind <= 13 && !(kind==13 && vTint.g<.8)) {
        // V measures time since crossing the crest. Waves arriving along the channel
        // travel around the lip and stretch under gravity as the sheet accelerates.
        float t = UV.y;
        float rate = kind == 13 ? .165 : .486;
        float phase = t - Seconds * rate + vTint.b;
        float corrugation = textureLod(Flow, vec2(UV.x*.209 + vTint.b, phase*.724), 3.).g - .52;
        float falling = smoothstep(-.05, .28, t);
        float bulge = (corrugation * 2.64 + sin(phase*19. + p.x*.09) * 1.37);
        if (kind==13) bulge *= .45;
        p.y += bulge * (1.-falling);
        p.z += bulge * falling;
        p.x += falling * (sin(phase*15.+UV.x*2.35) + corrugation*1.17) * (.28+max(t,0.)*1.68)*(kind==13?.427:1.);
    }
    if (kind == 14) {
        vec2 st = p.xy / vec2(430., 151.);
        float swell = textureLod(Waves,st+vec2(.007,-.048)*Seconds, 3.).r;
        swell += textureLod(Waves,st*vec2(-1.35,1.52)+vec2(.023,.037)*Seconds, 3.).r - .794;
        p.y += swell*5.7*UV.y;
        p.z += swell*2.9*UV.y;
    }
    if (Island) {
        if (kind == 1 || kind == 5) {
            float wind = sin(p.y*.026 + p.x*.012 + Seconds*1.61);
            float flutter = sin(p.z*.124 + p.y*.059 + Seconds*3.48);
            p.x += (wind + .38 * flutter) * (kind == 5 ? 2.4 : 1.18);
            p.y += flutter * .44;
        }
        vec3 focus = vec3(1214., 546., 0.);
        p -= focus;
        float arc = .046 * sin(Seconds*.207);
        float pitch = .011 * sin(Seconds*.316 + .7);
        p.xz = rotation(arc) * p.xz;
        p.yz = rotation(pitch) * p.yz;
        p += focus;
        if (!actor && kind != 4 && kind != 5) {
            p.y += 5.88 * sin(Seconds*.55);
        }
    }
    vAltitude = Position.y;
    vWorld = p;
    gl_Position = vec4(Frame.xy + p.xy * Frame.zw, -p.z / 2048., 1.);
}
