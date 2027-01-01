package dev.chelauncher.menu;

import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;

import com.mojang.blaze3d.systems.RenderSystem;
import com.mojang.logging.LogUtils;
import net.minecraft.client.gui.GuiGraphics;
import org.joml.Matrix4f;
import org.lwjgl.system.MemoryUtil;

import static org.lwjgl.opengl.GL32C.*;

/** The launcher and client share the projected rays, the luminous cel and
 * the fragment shader. Only the GUI projection and texture crop differ. */
final class PrismMatter implements AutoCloseable {
    private static final int HEADER = 24;
    private static final int STRIDE = 40;
    private static final String VERTEX = """
        #version 150
        in vec2 Position;
        in vec4 TintAndType;
        in vec4 UV;
        uniform mat4 projection;
        uniform float radius, massTime;
        uniform bool platePass;
        uniform vec2 origin;
        out vec2 uv, prism;
        out vec3 light;
        out vec4 lane;
        void main() {
            if (platePass) {
                uv = vec2(gl_VertexID & 1, gl_VertexID >> 1);
                vec2 plane = uv * vec2(1672.,941.) - origin;
                gl_Position = projection * vec4(plane, 0., 1.);
                lane = vec4(0.);
                prism = vec2(0.);
                light = vec3(1.);
                return;
            }
            vec2 position = Position * radius;
            gl_Position = projection * vec4(position, 0., 1.);
            uv = (position + origin) / vec2(1672.,941.);
            prism = vec2(TintAndType.x + TintAndType.z * massTime, TintAndType.y);
            lane = vec4(TintAndType.w, UV.x, UV.zw);
            light = vec3(UV.y, Position);
        }
        """;
    private static final String INPUT = """
        #version 150
        uniform int theme;
        uniform bool platePass;
        uniform vec2 origin;
        uniform float opacity, elapsed;
        uniform sampler2D ink;
        in vec2 uv, prism;
        in vec3 light;
        out vec4 Color;
        """;
    private static final String OUTPUT = """

        void main() {
            vec4 source = texture(ink,uv);
            if (platePass) {
                vec2 v = (uv * vec2(1672.,941.) - origin) * (1004./1672.);
                vec3 rgb = stampFlow(source.rgb,v,elapsed);
                Color = vec4(min(vec3(1.),rgb),1.) * (source.a * opacity);
            } else {
                Color = emission() * (opacity * source.a);
            }
        }
        """;
    private final Matrix4f matrix = new Matrix4f();
    private final float[] values = new float[16];
    private int program, vao, vbo, ebo, elements;
    private int projection, seconds, opacity, elapsed, platePass;
    private boolean tried;
    private float clock;

    private static byte[] read(String file) throws IOException {
        try (InputStream stream = ModResources.open(file)) {
            return stream.readAllBytes();
        }
    }

    private void upload(PrismLayers.Art art, int matter) throws IOException {
        String id = switch (art) {
            case QUASAR -> "a";
            case WARM -> "b";
            case ARC -> "c";
        };
        byte[] mesh = read("models/disk-" + id + ".bin");
        ByteBuffer data = ByteBuffer.wrap(mesh).order(ByteOrder.LITTLE_ENDIAN);
        if (mesh.length < HEADER || data.getInt() != 0x314F4C43) throw new IOException("Unknown orbital mesh");
        clock = data.getFloat();
        int vertices = data.getInt();
        elements = data.getInt();
        int tracks = data.getInt(), steps = data.getInt();
        if (vertices <= 0 || vertices > 65535 || elements <= 0 || elements % 3 != 0
            || tracks != 20 || steps != 192 || !(clock > 0 && clock < 100)
            || HEADER + (long) vertices * STRIDE + 2L * elements + tracks * (steps * 3L + 1) * 4 != mesh.length) {
            throw new IOException("Invalid orbital mesh size");
        }
        int vertexSize = vertices * STRIDE;
        data.position(HEADER + vertexSize);
        for (int i = 0; i < elements; i++) {
            if (Short.toUnsignedInt(data.getShort()) >= vertices) throw new IOException("Invalid orbit index");
        }
        String material = new String(read("materials/emission.glsl"), StandardCharsets.UTF_8);
        Stage.antialiasTitle(matter);
        program = Stage.link(VERTEX, INPUT + material + OUTPUT);
        int prevProgram = glGetInteger(GL_CURRENT_PROGRAM);
        int prevVao = glGetInteger(GL_VERTEX_ARRAY_BINDING);
        int prevBuffer = glGetInteger(GL_ARRAY_BUFFER_BINDING);
        ByteBuffer bytes = MemoryUtil.memAlloc(vertexSize + 2 * elements);
        try {
            glUseProgram(program);
            projection = glGetUniformLocation(program, "projection");
            seconds = glGetUniformLocation(program, "massTime");
            opacity = glGetUniformLocation(program, "opacity");
            platePass = glGetUniformLocation(program, "platePass");
            elapsed = glGetUniformLocation(program, "elapsed");
            glUniform2f(glGetUniformLocation(program, "origin"), art.cx, art.cy);
            glUniform1f(glGetUniformLocation(program, "radius"), art.radius);
            glUniform1i(glGetUniformLocation(program, "theme"), art.ordinal());
            glUniform1i(glGetUniformLocation(program, "ink"), 0);
            glUniform1i(glGetUniformLocation(program, "matter"), 1);
            bytes.put(mesh, HEADER, bytes.capacity()).flip();
            vao = glGenVertexArrays();
            glBindVertexArray(vao);
            vbo = glGenBuffers();
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glBufferData(GL_ARRAY_BUFFER, bytes.limit(vertexSize), GL_STATIC_DRAW);
            for (int i = 0; i < 3; i++) {
                glEnableVertexAttribArray(i);
                glVertexAttribPointer(i, i == 0 ? 2 : 4, GL_FLOAT, false, STRIDE, i == 0 ? 0L : i == 1 ? 8L : 24L);
            }
            ebo = glGenBuffers();
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ebo);
            glBufferData(GL_ELEMENT_ARRAY_BUFFER, bytes.clear().position(vertexSize), GL_STATIC_DRAW);
        } finally {
            MemoryUtil.memFree(bytes);
            glBindVertexArray(prevVao);
            glBindBuffer(GL_ARRAY_BUFFER, prevBuffer);
            glUseProgram(prevProgram);
        }
    }

    /** Return false when the standard GUI blit should draw the plate. */
    boolean draw(GuiGraphics g, PrismLayers.Art art, int ink, int matter, float alpha, float age) {
        if (alpha <= 0) return true;
        if (!tried) {
            tried = true;
            try {
                upload(art, matter);
            } catch (IOException | RuntimeException error) {
                close();
                if (MenuTour.ENABLED) throw new IllegalStateException(error);
                LogUtils.getLogger().warn("Could not display the luminous disk", error);
            }
        }
        if (program == 0) return false;
        g.flush();
        int prevVao = glGetInteger(GL_VERTEX_ARRAY_BINDING), prevProgram = glGetInteger(GL_CURRENT_PROGRAM);
        int prevUnit = glGetInteger(GL_ACTIVE_TEXTURE);
        boolean cull = glIsEnabled(GL_CULL_FACE), depth = glIsEnabled(GL_DEPTH_TEST), blend = glIsEnabled(GL_BLEND);
        int src = glGetInteger(GL_BLEND_SRC_RGB), dst = glGetInteger(GL_BLEND_DST_RGB);
        int srcAlpha = glGetInteger(GL_BLEND_SRC_ALPHA), dstAlpha = glGetInteger(GL_BLEND_DST_ALPHA);
        glActiveTexture(GL_TEXTURE0);
        int prev0 = glGetInteger(GL_TEXTURE_BINDING_2D);
        glActiveTexture(GL_TEXTURE1);
        int prev1 = glGetInteger(GL_TEXTURE_BINDING_2D);
        try {
            glBindTexture(GL_TEXTURE_2D, matter);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, ink);
            glDisable(GL_CULL_FACE);
            glDisable(GL_DEPTH_TEST);
            glEnable(GL_BLEND);
            glBlendFuncSeparate(GL_ONE, GL_ONE_MINUS_SRC_ALPHA, GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
            glUseProgram(program);
            glBindVertexArray(vao);
            matrix.set(RenderSystem.getProjectionMatrix()).mul(RenderSystem.getModelViewMatrix()).mul(g.pose().last().pose());
            glUniformMatrix4fv(projection, false, matrix.get(values));
            glUniform1f(seconds, age * clock);
            glUniform1f(elapsed, age);
            glUniform1f(opacity, alpha);
            glUniform1i(platePass, 1);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            glUniform1i(platePass, 0);
            glDrawElements(GL_TRIANGLES, elements, GL_UNSIGNED_SHORT, 0L);
            return true;
        } finally {
            glBindVertexArray(prevVao);
            glUseProgram(prevProgram);
            glBlendFuncSeparate(src, dst, srcAlpha, dstAlpha);
            if (!blend) glDisable(GL_BLEND);
            if (depth) glEnable(GL_DEPTH_TEST);
            if (cull) glEnable(GL_CULL_FACE);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, prev0);
            glActiveTexture(GL_TEXTURE1);
            glBindTexture(GL_TEXTURE_2D, prev1);
            glActiveTexture(prevUnit);
        }
    }

    @Override public void close() {
        if (ebo != 0) glDeleteBuffers(ebo);
        if (vbo != 0) glDeleteBuffers(vbo);
        if (vao != 0) glDeleteVertexArrays(vao);
        if (program != 0) glDeleteProgram(program);
        ebo = vbo = vao = program = 0;
    }
}
