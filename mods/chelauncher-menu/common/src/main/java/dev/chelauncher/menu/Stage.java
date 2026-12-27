package dev.chelauncher.menu;

import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.Set;

import org.lwjgl.system.MemoryUtil;

import static org.lwjgl.opengl.GL32C.*;

/** A Blender scene. Coordinates match the painted sky, with the camera looking down -Z. */
final class Stage implements AutoCloseable {
    private static final Set<String> STAGES = Set.of("skyisland", "gears", "arcanum", "twilight", "farm", "wasteland", "dungeon", "reactor", "orbit");
    static final String WAVE = "materials/lake";
    private static final int HEADER = 28;
    private static final int KEYS = 256;
    private static final int STRIDE = 24;
    private final String name;
    private final int vertexBytes;
    private final int opaque;
    private final int transparent;
    private final String vert;
    private final String frag;
    private byte[] mesh;
    private int program;
    private int vao;
    private int vbo;
    private int ebo;
    private int frame;
    private int casting;
    private final boolean shadows;
    private final boolean floats;
    private int reflecting;
    private int time;
    private int motion;
    private final int clipRows;
    private final int motionOffset;
    private int flow;
    private int stone;
    private int waves;
    private final int lake;
    private final int lights;

    static Stage read(String name) throws IOException {
        return STAGES.contains(name) ? new Stage(name) : null;
    }

    private static byte[] readResource(String path) throws IOException {
        try (InputStream stream = ModResources.open(path)) {
            return stream.readAllBytes();
        }
    }

    private Stage(String name) throws IOException {
        this.name = name;
        mesh = readResource("models/" + name + ".mesh");
        vert = new String(readResource("stage.vert"), StandardCharsets.UTF_8);
        frag = new String(readResource("stage.frag"), StandardCharsets.UTF_8);
        ByteBuffer data = ByteBuffer.wrap(mesh).order(ByteOrder.LITTLE_ENDIAN);
        if (mesh.length < HEADER || data.getInt() != 0x34304D43) {
            throw new IOException("Unknown menu model format " + name);
        }
        int vertices = data.getInt();
        opaque = data.getInt();
        transparent = data.getInt();
        lake = data.getInt();
        lights = data.getInt();
        int clips = data.getInt();
        clipRows = 1 + clips * 3;
        if (clips < 0 || clips > KEYS || lake < 0 || lake % 3 != 0
            || lights < 0 || lights % 3 != 0 || vertices <= 0 || opaque < 0 || transparent < 0 || opaque % 3 != 0 || transparent % 3 != 0
            || mesh.length != HEADER + vertices * (long) STRIDE + (opaque + (long) transparent + lake + lights) * Integer.BYTES + clipRows * KEYS * 16L) {
            throw new IOException("Invalid menu model size " + name);
        }
        vertexBytes = vertices * STRIDE;
        motionOffset = vertexBytes + (opaque + transparent + lake + lights) * Integer.BYTES;
        boolean casts = false, buoyant = false;
        for (int i = 0; i < clips; i++) {
            buoyant |= data.getFloat(HEADER + motionOffset + i * 16 + 12) > 0;
            casts |= data.getFloat(HEADER + motionOffset + i * 16 + 4) > 0;
        }
        shadows = casts;
        floats = buoyant && lake > 0;
        data.position(HEADER + vertexBytes).limit(HEADER + motionOffset);
        while (data.hasRemaining()) {
            int index = data.getInt();
            if (index < 0 || index >= vertices) {
                throw new IOException("Invalid menu model index " + name);
            }
        }
    }

    private static void attach(int program, int type, String source) {
        int shader = glCreateShader(type);
        try {
            glShaderSource(shader, source);
            glCompileShader(shader);
            if (glGetShaderi(shader, GL_COMPILE_STATUS) == GL_FALSE) {
                throw new IllegalStateException(glGetShaderInfoLog(shader));
            }
            glAttachShader(program, shader);
        } finally {
            glDeleteShader(shader);
        }
    }

    static int link(String vert, String frag) {
        int program = glCreateProgram();
        try {
            attach(program, GL_VERTEX_SHADER, vert);
            attach(program, GL_FRAGMENT_SHADER, frag);
            glBindAttribLocation(program, 0, "Position");
            glBindAttribLocation(program, 1, "TintAndType");
            glBindAttribLocation(program, 2, "UV");
            glBindFragDataLocation(program, 0, "Color");
            glLinkProgram(program);
            if (glGetProgrami(program, GL_LINK_STATUS) == GL_FALSE) {
                throw new IllegalStateException(glGetProgramInfoLog(program));
            }
            return program;
        } catch (RuntimeException error) {
            glDeleteProgram(program);
            throw error;
        }
    }

    private static void material(int texture) {
        glBindTexture(GL_TEXTURE_2D, texture);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_REPEAT);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_REPEAT);
        mipmaps(8);
    }

    private static void mipmaps(int levels) {
        // DynamicTexture sets both MAX_LOD and MAX_LEVEL to zero in prepareImage.
        // Lifting just MAX_LEVEL leaves the sampling path stuck at full resolution.
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAX_LOD, levels);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, levels);
        glGenerateMipmap(GL_TEXTURE_2D);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR);
    }

    static void antialiasTitle(int texture) {
        int previous = glGetInteger(GL_TEXTURE_BINDING_2D);
        try {
            glBindTexture(GL_TEXTURE_2D, texture);
            mipmaps(4);
            glTexParameterf(GL_TEXTURE_2D, GL_TEXTURE_LOD_BIAS, -.275f);
        } finally {
            glBindTexture(GL_TEXTURE_2D, previous);
        }
    }

    String flowMaterial() {
        return switch (name) {
            case "reactor" -> "materials/plasma";
            case "orbit" -> "materials/neptune";
            case "wasteland" -> "materials/magma";
            default -> "materials/flow";
        };
    }

    String surfaceMaterial() {
        return "orbit".equals(name) ? "materials/rings" : "materials/stone";
    }

    boolean hasWaterSurface() {
        return lake > 0;
    }

    void upload(int flowTexture, int stoneTexture, int waveTexture) {
        waves = waveTexture;
        flow = flowTexture;
        stone = stoneTexture;
        program = link(vert, frag);
        int prevTexture = glGetInteger(GL_TEXTURE_BINDING_2D);
        int prevProgram = glGetInteger(GL_CURRENT_PROGRAM);
        int prevVao = glGetInteger(GL_VERTEX_ARRAY_BINDING);
        int prevBuffer = glGetInteger(GL_ARRAY_BUFFER_BINDING);
        ByteBuffer bytes = MemoryUtil.memAlloc(mesh.length - HEADER);
        try {
            material(flow);
            material(stone);
            if (waves != 0) material(waves);
            glUseProgram(program);
            casting = glGetUniformLocation(program, "Casting");
            reflecting = glGetUniformLocation(program, "Reflecting");
            glUniform1i(glGetUniformLocation(program, "Nearby"), 5);
            glUniform1i(glGetUniformLocation(program, "Backdrop"), 6);
            glUniform1i(glGetUniformLocation(program, "Buoyant"), floats ? 1 : 0);
            frame = glGetUniformLocation(program, "Frame");
            time = glGetUniformLocation(program, "Seconds");
            glUniform1i(glGetUniformLocation(program, "Clips"), 2);
            glUniform1i(glGetUniformLocation(program, "Mirror"), 3);
            glUniform1i(glGetUniformLocation(program, "Waves"), 4);
            glUniform1i(glGetUniformLocation(program, "World"), switch (name) {
                case "gears" -> 1;
                case "arcanum" -> 2;
                case "twilight" -> 3;
                case "farm" -> 4;
                case "wasteland" -> 5;
                case "orbit" -> 6;
                case "reactor" -> 7;
                case "dungeon" -> 8;
                default -> 0;
            });
            glUniform1i(glGetUniformLocation(program, "Island"), "skyisland".equals(name) ? 1 : 0);
            glUniform1i(glGetUniformLocation(program, "Flow"), 0);
            glUniform1i(glGetUniformLocation(program, "Stone"), 1);
            bytes.put(mesh, HEADER, bytes.capacity()).flip();
            mesh = null;
            vao = glGenVertexArrays();
            glBindVertexArray(vao);
            vbo = glGenBuffers();
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glBufferData(GL_ARRAY_BUFFER, bytes.limit(vertexBytes), GL_STATIC_DRAW);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 3, GL_FLOAT, false, STRIDE, 0L);
            glEnableVertexAttribArray(1);
            glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, false, STRIDE, 12L);
            glEnableVertexAttribArray(2);
            glVertexAttribPointer(2, 2, GL_FLOAT, false, STRIDE, 16L);
            ebo = glGenBuffers();
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ebo);
            glBufferData(GL_ELEMENT_ARRAY_BUFFER, bytes.clear().position(vertexBytes).limit(motionOffset), GL_STATIC_DRAW);
            motion = glGenTextures();
            glBindTexture(GL_TEXTURE_2D, motion);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_REPEAT);
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA32F, KEYS, clipRows, 0, GL_RGBA, GL_FLOAT,
                bytes.clear().position(motionOffset));
        } finally {
            MemoryUtil.memFree(bytes);
            glBindTexture(GL_TEXTURE_2D, prevTexture);
            glBindVertexArray(prevVao);
            glBindBuffer(GL_ARRAY_BUFFER, prevBuffer);
            glUseProgram(prevProgram);
        }
    }

    // Use a private VAO. Restore the exact GL state cached by RenderSystem before GUI rendering resumes.
    void draw(StageSurface surface, int background, float x, float y, float w, float h,
              int imageWidth, int imageHeight, float seconds, float alpha) {
        if (alpha <= 0) {
            return;
        }
        int prevProgram = glGetInteger(GL_CURRENT_PROGRAM);
        int prevVao = glGetInteger(GL_VERTEX_ARRAY_BINDING);
        int prevUnit = glGetInteger(GL_ACTIVE_TEXTURE);
        boolean depth = glIsEnabled(GL_DEPTH_TEST);
        boolean mask = glGetBoolean(GL_DEPTH_WRITEMASK);
        int compare = glGetInteger(GL_DEPTH_FUNC);
        boolean cull = glIsEnabled(GL_CULL_FACE);
        boolean blend = glIsEnabled(GL_BLEND);
        boolean samples = glIsEnabled(GL_MULTISAMPLE);
        glActiveTexture(GL_TEXTURE0);
        int prev0 = glGetInteger(GL_TEXTURE_BINDING_2D);
        glActiveTexture(GL_TEXTURE1);
        int prev1 = glGetInteger(GL_TEXTURE_BINDING_2D);
        glActiveTexture(GL_TEXTURE2);
        int prev2 = glGetInteger(GL_TEXTURE_BINDING_2D);
        glActiveTexture(GL_TEXTURE3);
        int prev3 = glGetInteger(GL_TEXTURE_BINDING_2D);
        glActiveTexture(GL_TEXTURE4);
        int prev4 = glGetInteger(GL_TEXTURE_BINDING_2D);
        glActiveTexture(GL_TEXTURE5);
        int prev5 = glGetInteger(GL_TEXTURE_BINDING_2D);
        glActiveTexture(GL_TEXTURE6);
        int prev6 = glGetInteger(GL_TEXTURE_BINDING_2D);
        try {
            glBindVertexArray(vao);
            glDisable(GL_CULL_FACE);
            glEnable(GL_MULTISAMPLE);
            glBindTexture(GL_TEXTURE_2D, background);
            surface.begin(background, x, y, w, h, shadows);
            glActiveTexture(GL_TEXTURE2);
            glBindTexture(GL_TEXTURE_2D, motion);
            glActiveTexture(GL_TEXTURE1);
            glBindTexture(GL_TEXTURE_2D, stone);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, flow);
            glUseProgram(program);
            glUniform4f(frame, 2*x-1, 1-2*(y+h), 2*w/imageWidth, 2*h/imageHeight);
            glUniform1f(time, seconds);
            if (floats) {
                glActiveTexture(GL_TEXTURE5);
                surface.beginNearby();
                glUniform1i(reflecting, 1);
                glDrawElements(GL_TRIANGLES, opaque, GL_UNSIGNED_INT, 0L);
                glUniform1i(reflecting, 0);
                surface.endNearby();
                glActiveTexture(GL_TEXTURE0);
            }
            if (shadows) {
                glUniform1i(casting, 1);
                glDrawElements(GL_TRIANGLES, opaque, GL_UNSIGNED_INT, 0L);
                glUniform1i(casting, 0);
                surface.shadowed(background, x, y, w, h);
                glBindTexture(GL_TEXTURE_2D, flow);
                glUseProgram(program);
            }
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LEQUAL);
            glDepthMask(true);
            glClear(GL_DEPTH_BUFFER_BIT);
            if (opaque > 0) {
                glDrawElements(GL_TRIANGLES, opaque, GL_UNSIGNED_INT, 0L);
            }
            if (transparent > 0) {
                // Prepass removes the back of a curved, transparent sheet. Without it
                // the horizontal quads show through each other as the camera moves.
                glColorMask(false, false, false, false);
                glDrawElements(GL_TRIANGLES, transparent, GL_UNSIGNED_INT, (long) opaque * Integer.BYTES);
                glColorMask(true, true, true, true);
                glDepthFunc(GL_EQUAL);
                glEnable(GL_BLEND);
                glDrawElements(GL_TRIANGLES, transparent, GL_UNSIGNED_INT, (long) opaque * Integer.BYTES);
            }
            if (lake > 0) {
                // Capture the moving objects before shading their reflection on the river.
                glActiveTexture(GL_TEXTURE3);
                glBindTexture(GL_TEXTURE_2D, surface.reflection());
                glActiveTexture(GL_TEXTURE4);
                glBindTexture(GL_TEXTURE_2D, waves);
                glEnable(GL_BLEND);
                glDepthFunc(GL_LEQUAL);
                glDrawElements(GL_TRIANGLES, lake, GL_UNSIGNED_INT, (long) (opaque + transparent) * Integer.BYTES);
            }
            if (lights > 0) {
                glEnable(GL_BLEND);
                glDepthFunc(GL_LEQUAL);
                glDepthMask(false);
                int src = glGetInteger(GL_BLEND_SRC_RGB), dst = glGetInteger(GL_BLEND_DST_RGB);
                int srcAlpha = glGetInteger(GL_BLEND_SRC_ALPHA), dstAlpha = glGetInteger(GL_BLEND_DST_ALPHA);
                glBlendFuncSeparate(GL_ONE, GL_ONE, GL_ZERO, GL_ONE);
                glDrawElements(GL_TRIANGLES, lights, GL_UNSIGNED_INT, (long) (opaque + transparent + lake) * Integer.BYTES);
                glBlendFuncSeparate(src, dst, srcAlpha, dstAlpha);
            }
            surface.finish(alpha);
        } finally {
            surface.restore();
            glDepthMask(mask);
            glDepthFunc(compare);
            if (cull) glEnable(GL_CULL_FACE);
            if (depth) glEnable(GL_DEPTH_TEST); else glDisable(GL_DEPTH_TEST);
            if (blend) glEnable(GL_BLEND); else glDisable(GL_BLEND);
            if (!samples) glDisable(GL_MULTISAMPLE);
            glBindVertexArray(prevVao);
            glUseProgram(prevProgram);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, prev0);
            glActiveTexture(GL_TEXTURE1);
            glBindTexture(GL_TEXTURE_2D, prev1);
            glActiveTexture(GL_TEXTURE2);
            glBindTexture(GL_TEXTURE_2D, prev2);
            glActiveTexture(GL_TEXTURE3);
            glBindTexture(GL_TEXTURE_2D, prev3);
            glActiveTexture(GL_TEXTURE4);
            glBindTexture(GL_TEXTURE_2D, prev4);
            glActiveTexture(GL_TEXTURE5);
            glBindTexture(GL_TEXTURE_2D, prev5);
            glActiveTexture(GL_TEXTURE6);
            glBindTexture(GL_TEXTURE_2D, prev6);
            glActiveTexture(prevUnit);
        }
    }

    @Override
    public void close() {
        if (vao != 0) glDeleteVertexArrays(vao);
        if (vbo != 0) glDeleteBuffers(vbo);
        if (ebo != 0) glDeleteBuffers(ebo);
        if (program != 0) glDeleteProgram(program);
        if (motion != 0) glDeleteTextures(motion);
        vao = vbo = ebo = motion = program = 0;
    }
}
