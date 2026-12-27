#version 150
uniform sampler2D Stone;
uniform sampler2D Backdrop;
uniform vec4 Frame;
uniform sampler2D Mirror;
uniform sampler2D Waves;
uniform int World;
uniform sampler2D Flow;
uniform float Seconds;
uniform bool Island;
uniform bool Casting;
uniform bool Reflecting;
uniform bool Buoyant;
uniform sampler2D Nearby;
in vec3 vTint;
in vec3 vWorld;
in vec3 vLocal;
in float vAltitude;
in float vPhase;
in vec2 vUV;
flat in int kind;
out vec4 Color;

// The shore is keyed in image space. A normal from two capillary wave trains
// directs the reflected view toward the scene drawn in this very frame.
float wave(vec2 p) {
    vec2 uv = p/vec2(430.,151.);
    float a = texture(Waves,uv+vec2(.007,-.048)*Seconds).r;
    float b = texture(Waves,uv*vec2(-1.35,1.52)+vec2(.023,.037)*Seconds).r;
    return a+.57*b;
}

float pool(vec2 p, vec2 origin, float size) {
    float r = length((p-origin)*vec2(.52,1.64));
    return sin(r*.49-Seconds*3.85)*exp(-r/size);
}

// The impact is a flattened patch in the same coordinates as the ripples. Travel
// continues from the foot of the sheet into the apron, breaking up with the lake.
vec3 impact(vec3 poolColor, vec2 p, vec2 origin, vec2 radii, float phase, vec3 tint) {
    vec2 d = (p-origin) / radii;
    // The projected sheet narrows to just a few pixels. Filter across a half pixel
    // of its footprint to keep small flecks from sparkling on compact displays.
    float pixel = .54*max(fwidth(d.x),fwidth(d.y));
    if (dot(d,d)>4.) return poolColor;
    float r = length(d);
    float travel = (.97 + r*.32 + phase - Seconds*.486)*.724;
    float lineLod = clamp(log2(pixel*.232*float(textureSize(Flow,0).y)),1.,6.);
    float cellLod = clamp(log2(pixel*.255*float(textureSize(Waves,0).y)),1.,6.);
    vec3 stream = textureLod(Flow,vec2(.123*d.x+phase+.1045,travel),lineLod).rgb;
    float cells = textureLod(Waves,vec2(.134*d.x,.255*r-Seconds*.123)+vec2(.35,.163),cellLod).r;
    float churn = clamp(stream.g*.49+cells*.94,0.,1.);
    float core = 1.-smoothstep(.26,1.31,r-.52*(churn-.55));
    float crest = 1.-smoothstep(.03,.24,abs(r-1.045-.25*(cells-.45)));
    float flecks = (.28+.72*smoothstep(.35,.82,churn));
    float froth = core*(.63+.37*flecks)+crest*flecks*.43;
    vec3 aerated = mix(tint,vec3(.94,.99,1.),smoothstep(.39,.91,churn));
    return mix(poolColor,aerated,clamp(froth,0.,.94));
}

vec4 lake() {
    vec2 p = vWorld.xy;
    float slopeX = wave(p+vec2(3.,0.))-wave(p-vec2(3.,0.));
    float slopeY = wave(p+vec2(0.,1.4))-wave(p-vec2(0.,1.4));
    float bank = 941.-vUV.x;
    float distance = max(0.,bank-p.y);
    float rings = 0.;
    if (World==1) {
        rings = pool(p, vec2(801.,198.),30.) + .48*pool(p,vec2(1348.,134.),15.);
        float a = Seconds*.16534698+.23;
        vec2 bird = vec2(1321.+127.*sin(a),99.+12.*cos(a)-10.795*sin(a));
        rings += .44*pool(p,bird,18.);
    }
    if (World==2) rings = pool(p,vec2(956.,196.),27.);
    if (World==8) {
        float age = fract(Seconds/6.82+.59-.39);
        float dist = length((p-vec2(673.,113.))*vec2(.495,1.8));
        float packet = exp(-abs(dist-age*171.)*.167);
        rings = sin(.79*dist-age*117.)*packet*1.7*exp(-age*4.8);
        slopeX *= .32;
        slopeY *= .46;
    }
    if (World==3) {
        slopeX *= .52;
        slopeY *= .46;
    }
    slopeY += rings*.14;
    vec2 bent = vec2(slopeX*1.25,slopeY) * min(134.,23.+distance*1.15);
    vec2 reflection = vec2(p.x,bank+distance*.865)+bent;
    vec2 st = (Frame.xy+reflection*Frame.zw)*.5+.5;
    vec3 mirrored = texture(Mirror,st).rgb;
    float light = clamp(.35+abs(slopeY)*1.3, .25,.88);
    vec3 base = mix(vTint,mirrored*vec3(.69,.825,.95),light);
    float shine = smoothstep(.028,.145,slopeY+.034);
    vec3 glint = vec3(.14,.27,.39)*.26;
    if (World==1) {
        float x = p.x + bent.x*.49;
        float warmth = exp(-abs(x-778.)*.035) + exp(-abs(x-1336.)*.048)
            + .35*exp(-abs(x-1099.)*.055) + .29*exp(-abs(x-971.)*.058);
        glint += vec3(1.,.51,.114)*warmth*1.83;
        base += vec3(.16,.047,.006)*warmth;
        base += vec3(.26,.41,.42)*max(0.,rings)*.56;
    }
    if (World==2) {
        float x = p.x + bent.x*.60;
        float mist = exp(-abs(x-956.)*.035);
        float spell = exp(-abs(x-1061.)*.032);
        glint += vec3(.56,.685,1.)*mist*1.52;
        glint += vec3(.93,.39,1.)*spell*.84;
        base += vec3(.093,.071,.15)*mist+vec3(.11,.024,.094)*spell;
        base += vec3(.62,.67,.95)*max(0.,rings)*.42;
    }
    if (World==3) {
        float x = p.x + bent.x*.9;
        float warmth = exp(-abs(x-900.)*.061) + exp(-abs(x-1021.)*.053)
            + .79*exp(-abs(x-1123.)*.039) + 1.21*exp(-abs(x-1243.)*.042)
            + .81*exp(-abs(x-1399.)*.038);
        float blue = exp(-abs(x-1465.)*.044) + exp(-abs(x-375.)*.045);
        float silvery = exp(-abs(x-931.)*.031);
        vec2 moon = abs((p-vec2(931.,151.))+bent*vec2(.98,1.35));
        float lunar = 1.-smoothstep(24.,38.,max(moon.x,moon.y));
        warmth *= (1.-.86*smoothstep(29.,242.,distance));
        blue *= smoothstep(13.,76.,distance);
        glint += vec3(1.,.51,.123)*warmth*1.34;
        float window = smoothstep(.015,.081,slopeY+.009);
        base += vec3(.76,.38,.085)*warmth*window*window*.59;
        glint += vec3(.084,.74,.98)*blue*.84;
        glint += vec3(.83,.78,.62)*silvery;
        base *= vec3(.79,.88,.93);
        base = mix(base,vec3(1.,.89,.735),lunar*.92);
        base += vec3(.159,.048,.009)*warmth;
        base += vec3(.08,.106,.157)*silvery+vec3(.01,.077,.106)*blue;
        base += vec3(.021,.071,.156)*(1.-smoothstep(561.,883.,x));
    }
    if (World==4) {
        float x = p.x + bent.x*.671;
        float warmth = exp(-abs(x-176.)*.033)+exp(-abs(x-421.)*.048);
        glint += vec3(1.,.51,.157)*warmth*1.72;
        base += vec3(.156,.046,.017)*warmth+vec3(.017,.036,.044);
    }
    if (World==8) {
        float x = p.x + bent.x*.71;
        vec3 floorColor = texture(Backdrop,vec2(p.x/1672.,1.-p.y/941.)).rgb;
        float flicker = 1.+.097*sin(Seconds*2.569)+.061*sin(Seconds*5.829);
        float warm = exp(-abs(x-864.)*.029) + exp(-abs(x-1221.)*.054)*.76
            + exp(-abs(x-1465.)*.037);
        float wet = .18+.48*smoothstep(.15,.55,floorColor.r-floorColor.b);
        float ripple = smoothstep(.013,.079,slopeY+.023);
        vec3 torches = mirrored*vec3(.83,.594,.349) + vec3(1.,.52,.092)*warm*ripple;
        base = mix(floorColor,torches,wet*.735);
        base += vec3(.24,.125,.027)*warm*ripple;
        base *= flicker;
        base += vec3(.37,.588,.74)*max(0.,rings)*.66;
    }
    if (World==7) {
        vec3 walkway = texture(Backdrop,vec2(p.x/1672.,1.-p.y/941.)).rgb;
        float wet = smoothstep(.026,.236,walkway.b-walkway.r);
        float beam = exp(-abs(p.x+bent.x*.78-1204.)*.035);
        vec3 plasma = texture(Flow,p.xy*vec2(.001,.003)+vec2(.012,-.245)*Seconds).rgb;
        base = walkway*(.92+.094*sin(Seconds*1.197+p.y*.038)*wet);
        base += (mirrored*vec3(.107,.236,.276)+plasma*.315+vec3(.034,.091,.139))*wet*beam;
        glint *= .34;
    }
    base += glint * (.023+shine*shine);
    vec2 swell = vec2(slopeX*8.,slopeY*3.);
    if (World==1) {
        base = impact(base,p+swell,vec2(801.,198.),vec2(29.,7.6),.380392,vec3(.39,.67,.68));
        base = impact(base,p+swell*.46,vec2(1348.,134.),vec2(11.,3.2),.760784,vec3(.42,.64,.65));
    } else if (World==2) {
        base = impact(base,p+swell,vec2(956.,196.),vec2(23.,6.4),.380392,vec3(.49,.65,.95));
    }
    if (Buoyant) {
        vec2 ray = p+vec2(slopeX,slopeY)*76.;
        vec4 local = texture(Nearby, (Frame.xy+ray*Frame.zw)*.5+.5);
        base = mix(base,local.rgb*vec3(.57,.74,.85),local.a*.72);
    }
    return vec4(base, vUV.y*.997);
}

vec4 fallingWater() {
    float u = vUV.x;
    float t = vUV.y;
    float velocity = kind == 13 ? .165 : .486;
    float distanceAlongFlow = t - Seconds * velocity + vTint.b;
    float slide = distanceAlongFlow * .724;
    vec3 primary = texture(Flow, vec2(u*.209+vTint.b, slide)).rgb;
    vec3 ribbons = texture(Flow, vec2(.875 + vTint.b - u*.323 + primary.r*.015, slide*1.64 + .33)).rgb;
    float edge = 1.-smoothstep(.0,.067,min(u,1.-u));
    float mist = smoothstep(.73,.99,t);
    float crest = 1. - smoothstep(.01,.17,abs(t));
    if (kind==13) {
        float core = smoothstep(.081,.87,primary.g*.91 + ribbons.g*.547);
        float heat = smoothstep(.34,.95,primary.r*.47+ribbons.r*.61);
        vec3 molten = mix(vec3(.363,.024,.021),vec3(.959,.194,.013),heat);
        molten += vec3(.323,.762,.183)*core;
        if (vTint.g<.8) {
            float blend = smoothstep(.0,.28,min(u,1.-u));
            return vec4(molten+vec3(.117,.047,.0),blend*.74);
        }
        float lip = smoothstep(.069,.218,min(u,1.-u));
        molten *= mix(.64,.99,lip)*(.18+vTint.r);
        molten += vec3(.187,.174,.017)*(mist+crest);
        return vec4(molten,.979);
    }
    float light = primary.r*.68 + ribbons.g*.46;
    float foam = smoothstep(.56,.91,light) + edge*.58 + crest*.38;
    vec3 rgb = primary*.57 + ribbons*.31 + vec3(.064,.17,.27);
    if (kind == 11) rgb = rgb * vec3(1.,.98,1.15) + vec3(.092,0.,.069);
    if (kind == 12) rgb = rgb * vec3(.81,.8,.71) + vec3(.09,.074,.037);
    rgb = mix(rgb, vec3(.90,1.,1.), min(1.,foam+mist*.6));
    float alpha = .58 + .36*light + min(.18, foam*.3);
    if (kind == 10) {
        float pearls = smoothstep(.74,.97,ribbons.r*.73+primary.g*.44);
        rgb += vec3(.24,.235,.19)*pearls;
        alpha *= 1.-mist;
    }
    return vec4(rgb * mix(vec3(.67,.87,.94), vec3(1.), vTint.r), min(1.,alpha));
}

vec4 actor() {
    vec3 n = normalize(cross(dFdx(vWorld), dFdy(vWorld)));
    if (Reflecting) n = -n;
    vec3 sun = normalize(vec3(.58,.8,.42));
    float lambert = max(0.,dot(n,sun));
    float rim = pow(1.-clamp(n.z,0.,1.),2.);
    float gloss = pow(max(0.,dot(n,normalize(sun+vec3(0.,0.,1.)))),15.);
    vec3 base = vTint*(vec3(.55,.61,.72)+n.y*.134+lambert*vec3(.73,.65,.51));
    if (World==1) {
        vec3 amber = normalize(vec3(-.69,.75,.22));
        float sunlit = max(0.,dot(n,amber));
        vec2 st = vLocal.xy + .41*vLocal.zz;
        if (length(vLocal)>4.) st /= 100.;
        float grain = texture(Stone, st * vec2(2.,4.)).r;
        base = vTint*(vec3(.66,.568,.52)+sunlit*vec3(.64,.55,.42)+n.y*.19);
        base *= .277+grain*1.25;
        base += vec3(.42,.178,.047)*rim*(.068+sunlit);
        if (kind==7) {
            vec3 halfVector = normalize(amber + vec3(0.,0.,1.));
            gloss = pow(max(0.,dot(halfVector,n)), 28.);
            base += vec3(1.,.876,.52)*gloss;
        }
        base *= .62+.38*smoothstep(164.,271.,vWorld.y);
        if (vWorld.y<160.) base += vTint*.23;
    }
    if (World==2) {
        vec3 moon = normalize(vec3(-.72,.92,.07));
        float silvery = max(0.,dot(n,moon));
        float warm = max(0.,dot(n,normalize(vec3(-.84,-.35,.17))))*smoothstep(1425.,1540.,vWorld.x);
        base = vTint*(vec3(.46,.382,.594)+silvery*vec3(.49,.54,.78)+warm*vec3(.64,.325,.012));
        if (vWorld.x>1412.) {
            float grain = texture(Stone,(vLocal.xy+.41*vLocal.zz) * vec2(3.2,5.3)).r;
            base *= .58+grain*.69;
        }
        base += vec3(.38,.28,.66)*rim*(.09+silvery);
        gloss = pow(max(0.,dot(n,normalize(moon+vec3(0.,0.,1.)))),27.);
    }
    if (World==3) {
        vec3 moon = normalize(vec3(-.57,.82,-.21));
        vec3 amber = normalize(vec3(-.758,.44,.49));
        float blue = max(0.,dot(n,moon));
        float warmth = max(0.,dot(n,amber))*smoothstep(1190.,1317.,vWorld.x)
            *smoothstep(335.,398.,vWorld.y);
        base = vTint*(vec3(.321,.342,.515)+blue*vec3(.285,.43,.63)+warmth*vec3(.98,.546,.116));
        if (vWorld.y<352.) {
            float bow = 1.-smoothstep(.21,.79,length(vLocal.xz));
            base += vTint * (vec3(.31,.13,.09)*bow + vec3(.115,.065,.114));
        }
        base += (vec3(.32,.54,.79)*blue+vec3(.59,.218,.048)*warmth)*rim*.74;
        float grain = texture(Stone,(vLocal.xy+.41*vLocal.zz) * vec2(3.2,5.3)).r;
        base *= .58+grain*.69;
    }
    if (World==4) {
        if (vWorld.x>1356. && vWorld.y>581. && vWorld.z>-100.) {
            // At the right edge the near leaves occlude the blades. Backlight separates
            // the blue component of the morning sky from the warm golden foliage.
            vec3 canopy = texture(Backdrop,vec2(vWorld.x/1672.,1.-vWorld.y/941.)).rgb;
            if (canopy.b<.36) discard;
        }
        vec3 sun = normalize(vec3(-.781,.56,-.17));
        float honey = max(0.,dot(n,sun));
        base = vTint*(vec3(.71,.582,.55)+honey*vec3(.88,.77,.353)+n.y*.148);
        base += vec3(.657,.304,.104)*rim*(.116+.92*honey);
        if (vWorld.y>435. && vWorld.z>-200.) {
            vec2 canvas = (vLocal.xy+vLocal.zz*.517)*vec2(4.,2.);
            float linen = texture(Stone,canvas).r;
            base *= .644+.67*linen;
        }
        if (vWorld.y>221. && vWorld.y<418. && vWorld.z>124. && vWorld.z<745.) {
            float top = smoothstep(13.,52.,vLocal.y);
            base = vTint*(vec3(.69,.544,.38)+top*.355+honey*.359);
            base += vec3(.37,.22,.07)*rim*honey;
        }
        if (vWorld.z < -200.) base = mix(base,vec3(.93,.75,.49),.178);
    }
    if (World==5) {
        vec3 backlight = normalize(vec3(-.386,.837,-.54));
        float ember = max(0.,dot(n,backlight));
        float grain = texture(Stone,(vLocal.xy+vLocal.zz*.381) * (vWorld.y>514.? 4.1 : .073)).r;
        base = vTint*(vec3(.471,.324,.419)+max(0.,-n.y)*vec3(.69,.276,.118));
        base += vec3(.281,.103,.071)*ember;
        base += vec3(.89,.252,.035)*rim*ember*.49;
        base *= .483+grain*1.02;
        if (vWorld.y>526.) {
            float corona = exp(-abs(length(vWorld.xy-vec2(1256.,739.))-176.)*.033);
            base = mix(base,vec3(.495,.108,.13),.44*smoothstep(121.,569.,-vWorld.z));
            base += vec3(.88,.365,.161)*corona*rim*.76;
        }
    }
    if (World==8) {
        vec3 fire = normalize(vec3(-.72,-.53,.357));
        float bounce = abs(dot(n,fire));
        float sunlit = max(0.,dot(n,normalize(vec3(-.42,.73,.081))));
        float heat = 1.+.087*sin(Seconds*2.47)+.043*sin(Seconds*4.21);
        base = vTint*(vec3(.417,.384,.428)+sunlit*vec3(.362,.451,.613)+bounce*vec3(.927,.61,.201)*heat);
        base += vec3(.676,.315,.023)*rim*bounce*.64;
        if (vWorld.y>581.) {
            float side = max(0.,-n.y)*.71 + abs(n.x)*.246;
            float torch = exp(-abs(vWorld.x-856.)*.0047);
            base = vTint*.649 + vec3(.193,.257,.397)*rim*sunlit;
            base += vec3(.64,.217,.037)*side*torch*rim;
            base = mix(base,vec3(.172,.308,.461),.57*smoothstep(0.,460.,-vWorld.z));
        }
        gloss = pow(max(0.,dot(n,normalize(fire+vec3(0.,0.,1.)))),27.);
    }
    if (World==7) {
        vec3 cyan = normalize(vec3(1204.-vWorld.x,571.-vWorld.y,-141.));
        float key = max(0.,dot(n,cyan));
        float orange = max(0.,dot(n,normalize(vec3(.71,.55,.561))));
        float lamp = exp(-abs(vWorld.x-1204.)*.003);
        base = vTint*(vec3(.39,.509,.615)+key*vec3(.031,.507,.649)+orange*vec3(.56,.337,.215));
        base += vec3(.024,.62,.868)*rim*(.874*key+lamp*.26);
        base += vec3(.67,.309,.115)*rim*orange*.32;
        if (vWorld.z>251.) {
            float grain = texture(Stone,(vLocal.xy+.36*vLocal.zz) * vec2(3.3,4.)).r;
            base *= .624+.562*grain;
        }
        gloss = pow(max(0.,dot(n,normalize(cyan+vec3(0.,0.,1.)))),27.);
        if (kind==7) {
            base += vec3(.087,.84,1.)*gloss;
            gloss = 0.;
        }
    }
    if (World==6) {
        vec3 key = normalize(vec3(-.78,.65,.195));
        float sunlit = max(0.,dot(n,key));
        float warmth = exp(-length(vWorld.xy-vec2(1251.,540.))*.033);
        float edge = max(0.,dot(n,normalize(vec3(.82,.48,-.4))));
        base = vTint*(vec3(.271,.369,.566)+sunlit*vec3(.893,.919,.938));
        base += vec3(.182,.469,.972)*rim*edge;
        base += vec3(.94,.441,.149)*warmth*(.465-.457*n.y);
        if (vWorld.z>251.) {
            float lantern = max(0.,dot(n,normalize(vec3(.86,.61,-.412))));
            base += vec3(.96,.516,.166)*lantern*(.39+.514*rim);
            base = mix(base,vec3(.039,.081,.166),.191);
        }
        if (vWorld.x<1100. && vWorld.z>-180. && vWorld.z<221.) base *= vec3(.704,.769,.874);
        gloss = pow(max(0.,dot(n,normalize(key+vec3(0.,0.,1.)))),27.);
        if (kind==7) {
            base += vec3(.60,.71,.83)*(gloss+.29*rim);
            gloss = 0.;
        }
    }
    if (kind == 7) base += vec3(.38,.27,.11)*(gloss+.49*rim);
    if (kind == 8) base = vTint * (World==1 ? 1.06 : World==2 ? 1.135 : 1.38);
    if (World==1 && kind==8) {
        // Backlit amber glass over a textured dial. Hands and tick marks stay opaque.
        vec2 face = (vWorld.xy-vec2(1094.,736.2))*vec2(.024,.021);
        float heat = 1.-min(1.,dot(face,face));
        float flecks = texture(Stone,face*.395+.5).r;
        base = vTint*vec3(1.,.823,.669)*(.826+.347*flecks+.29*heat);
        base += vec3(.098,.112,.097)*heat;
        base += vec3(.131,.091,.056)*max(0.,face.y-face.x)*heat;
    }
    if (World==4 && kind==8 && vWorld.y>418. && vWorld.z>-180.) {
        // Sunrise penetrates the linen. A narrow, darker band remains at the seams.
        float linen = texture(Stone,(vLocal.xy+vLocal.zz*.517)*vec2(4.,2.)).r;
        float flare = exp(-length((vWorld.xy-vec2(1025.,718.))*.0078));
        base = mix(vec3(.808,.594,.331),vTint, .39) * (.728+.428*linen+.11*n.y);
        base += vec3(.411,.376,.273)*flare;
    }
    if (kind == 9) {
        float height = smoothstep(-.25,.84,vAltitude);
        float light = clamp(.65*height+.22+.145*n.y+.20*lambert+.078*n.x,0.,1.);
        vec3 cloud = mix(vec3(.44,.67,.93),vec3(1.,.992,.957),light);
        base = mix(cloud,vec3(.69,.85,.98),.095);
    }
    if (Island) {
        float distanceHaze = smoothstep(328.,1100.,540.-vWorld.z);
        base = mix(base,vec3(.6,.846,1.),distanceHaze*.29);
    }
    return vec4(base,1.);
}

vec4 solid() {
    float grain = texture(Stone, vUV, .24).r;
    vec3 rgb = vTint * (.277+grain*1.226);
    if (Island) {
        if (kind == 2) {
            float shine = sin(vWorld.x*.027 - vWorld.y*.034 + Seconds*.657);
            rgb += vec3(.20,.13,.057) * pow(max(0.,shine), 15.);
        }
        if (kind == 3) rgb = vTint*(1.17+.12*sin(Seconds*2.164));
        bool nearRidge = kind == 4 || kind == 5;
        if (nearRidge) {
            float shade = smoothstep(128., 740., vWorld.x);
            rgb *= mix(vec3(.57,.65,.74),vec3(.98,1.,1.),shade);
        } else {
            float haze = smoothstep(525., 850., 941.-vWorld.y);
            rgb = mix(rgb, vec3(.27,.75,1.), .068+.51*haze);
            rgb += vec3(.103,.082,.051) * smoothstep(1000.,1550.,vWorld.x);
        }
    }
    return vec4(rgb,1.);
}

void main() {
    if (Reflecting) {
        if (vPhase < 0.) discard;
        Color = actor();
    }
    else if (Casting) {
        if (kind == 17) {
            Color = vec4(vec3(1.-exp(-3.9*dot(vUV,vUV))),1.);
            return;
        }
        if (World==4 && vWorld.y>418.) {
            // The sails cast a shadow on the slate roof and the tower only.
            float y = 941.-vWorld.y;
            float radius = y<249. ? (y-105.)*.961 : 91.+(y-228.)*.117;
            if (abs(vWorld.x-1222.) > radius) discard;
            Color = vec4(.394,.394,.394,1.);
            return;
        }
        Color = vec4(0.,0.,0.,1.);
    }
    else if (kind == 18) {
        // Tongues emerge from between the bars of the brazier. Preserve the foreground iron.
        vec2 st = vec2(vWorld.x/1672.,1.-vWorld.y/941.);
        float level = vWorld.x < 1175. ? 522. : 507.;
        if (World==8 && st.y*941. > level) {
            vec3 grate = texture(Backdrop, st).rgb;
            if (grate.r<.714 || grate.g<.188) discard;
        }
        float t = vPhase/.938+vLocal.y*.027;
        float heat = min(1.,t+.21*abs(vLocal.x)-.036*(vTint.g-.57));
        vec3 fire = mix(vec3(1.,.929,.598),vec3(1.,.407,.032),smoothstep(.132,.61,heat));
        fire = mix(fire,vec3(.923,.112,.006),smoothstep(.46,.961,heat));
        Color = vec4(fire,1.);
    }
    else if (kind == 16) {
        float r2 = dot(vUV, vUV);
        // Two scattering lengths: bright core close to the glass, softer fringe in the air.
        float scattering = exp(-7.*r2)*.49 + exp(-29.*r2)*.48;
        Color = vec4(scattering * vTint,0.);
    }
    else if (kind == 15) {
        float height = vPhase/.942;
        float density = .51*smoothstep(0.,.079,height)*(1.-smoothstep(.067,.955,height));
        Color = vec4(vTint,density);
    }
    else if (kind == 11 && World==7) {
        // V measures distance along the field. Two co-axial streams run at different speeds.
        vec3 inner = texture(Flow, vUV + vec2(.021,-.251)*Seconds).rgb;
        vec3 outer = texture(Flow, vUV*vec2(-1.,1.4)+vec2(.041,-.342)*Seconds).rgb;
        float core = smoothstep(.10,.99,cos(vUV.x*6.2831853));
        float energy = inner.g*.734 + outer.b*.416;
        vec3 field = vec3(.012,.103,.188) + inner*.621 + outer*.163;
        field += vec3(.382,.258,.278)*core;
        field += vec3(.62,.54,.42)*smoothstep(.72,1.08,energy);
        Color = vec4(field,.56+.327*core+.128*energy);
    }
    else if (kind == 19) {
        vec3 n = normalize(vWorld-vec3(1444.,713.,-1149.));
        vec3 sun = normalize(vec3(-.861,.493,.144));
        float illumination = clamp(dot(n,sun)+.08,0.,1.);
        float sunset = smoothstep(-.25,.25,dot(n,sun));
        // Feather the texture join while the rear hemisphere turns toward the viewer.
        vec2 uv = vec2(.073+.916*vUV.x,clamp(vUV.y,.002,.998));
        vec3 sky = texture(Flow,uv).rgb;
        if (vUV.x > .926) {
            vec3 seam = texture(Flow,uv-vec2(.916,0.)).rgb;
            sky = mix(sky,seam,smoothstep(.926,1.,vUV.x));
        }
        float grazing = 1.-clamp(n.z,0.,1.);
        vec3 atmosphere = vec3(.034,.401,.948)*pow(grazing,2.4)
                        + vec3(.427,.732,.98)*pow(grazing,8.);
        vec3 globe = sky * vec3(.709,.868,1.)*(.183+illumination*.83+.149*sunset);
        globe += vec3(.004,.028,.159)*(1.-sunset);
        Color = vec4(globe+atmosphere*(.31+.841*illumination),1.);
    }
    else if (kind == 20) {
        vec3 p = vWorld-vec3(1444.,713.,-1149.);
        vec3 sun = normalize(vec3(-.861,.493,.144));
        float d = dot(p,sun);
        float shade = d<0. ? smoothstep(435.,486.,length(p-sun*d)) : 1.;
        vec3 grains = texture(Stone,vUV).rgb;
        float alpha = min(1.,.371+grains.g*.951)*(.19+.81*vTint.g);
        vec3 ice = vec3(.115,.402,.989)+vec3(.679,.718,.497)*grains;
        Color = vec4(ice*(.335+.665*shade),alpha);
    }
    else if (kind == 21) Color = vec4(texture(Backdrop,vUV).rgb,1.);
    else if (kind == 22) {
        vec3 space = texture(Backdrop,vec2(vWorld.x/1672.,1.-vWorld.y/941.)).rgb;
        float air = exp(-vUV.x*6.79)*.659+exp(-vUV.x*28.)*.66;
        Color = vec4(space+vec3(.026,.504,.96)*air*vUV.y,1.);
    }
    else if (kind == 14) Color = lake();
    else if (kind >= 10) Color = fallingWater();
    else if (kind >= 6) Color = actor();
    else Color = solid();
}
