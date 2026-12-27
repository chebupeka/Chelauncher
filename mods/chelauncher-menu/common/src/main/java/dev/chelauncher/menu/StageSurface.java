package dev.chelauncher.menu;

import java.nio.ByteBuffer;

import static org.lwjgl.opengl.GL32C.*;

/** A shared, antialiased render target. A dissolve never doubles its video memory. */
final class StageSurface implements AutoCloseable {
    private static final String VERT = """
        #version 150
        out vec2 uv;
        void main() {
            uv = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
            gl_Position = vec4(uv * 2. - 1., 0., 1.);
        }
        """;
    private static final String FRAG = """
        #version 150
        in vec2 uv;
        uniform vec4 Bounds;
        uniform sampler2D Source;
        uniform sampler2D Occlusion;
        uniform float Opacity;
        out vec4 Color;
        void main() {
            if (Opacity == -1.) {
                Color = vec4(1.);
                return;
            }
            vec2 p = (uv - Bounds.xy) / Bounds.zw;
            vec3 c = texture(Source, p).rgb;
            if (Opacity == -2.) {
                vec2 stepSize = 1.94 / vec2(textureSize(Occlusion, 0));
                float a = texture(Occlusion, uv).r*4.;
                for (int j=-1;j<=1;j++) for(int i=-1;i<=1;i++) {
                    if (i==0 && j==0) continue;
                    float weight = (i==0 || j==0) ? 2. : 1.;
                    a += weight * texture(Occlusion, uv+vec2(i,j)*stepSize).r;
                }
                c *= mix(vec3(.33,.36,.48),vec3(1.), a / 16.);
            }
            Color = vec4(c, Opacity < 0. ? 1. : Opacity);
        }
        """;
    private final int[] viewport = new int[4];
    private int width, height, samples;
    private int draw, color, depth, resolve, texture;
    private int program, bounds, opacity;
    private int nearby, nearbyTexture, nearbyDepth;
    private final float[] clear = new float[4];
    private int lastReader, lastWriter;

    void begin(int background, float left, float top, float w, float h, boolean shadows) {
        lastReader = glGetInteger(GL_READ_FRAMEBUFFER_BINDING);
        lastWriter = glGetInteger(GL_DRAW_FRAMEBUFFER_BINDING);
        glGetIntegerv(GL_VIEWPORT, viewport);
        if (program == 0) {
            program = Stage.link(VERT, FRAG);
            glUseProgram(program);
            glUniform1i(glGetUniformLocation(program, "Occlusion"), 3);
            bounds = glGetUniformLocation(program, "Bounds");
            opacity = glGetUniformLocation(program, "Opacity");
        }
        glActiveTexture(GL_TEXTURE0);
        if (viewport[2] != width || viewport[3] != height) {
            resize(viewport[2], viewport[3]);
        }
        glViewport(0, 0, width, height);
        glBindFramebuffer(GL_FRAMEBUFFER, draw);
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_BLEND);
        // Java's image rows start at the top. GL framebuffer rows start at the bottom.
        screen(background, left, 1 - top, w, -h, shadows ? -1 : 1);
    }

    // Unlike the opposite shore, each floating actor has a different waterline.
    // Draw the reflected models at half resolution before sampling them through the waves.
    void beginNearby() {
        int w = Math.max(1, width / 2), h = Math.max(1, height / 2);
        if (nearby == 0) {
            int old = glGetInteger(GL_RENDERBUFFER_BINDING);
            nearby = glGenFramebuffers();
            glBindFramebuffer(GL_FRAMEBUFFER, nearby);
            nearbyTexture = colorTexture(w, h);
            nearbyDepth = glGenRenderbuffers();
            glBindRenderbuffer(GL_RENDERBUFFER, nearbyDepth);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT24, w, h);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, nearbyDepth);
            glBindRenderbuffer(GL_RENDERBUFFER, old);
            check();
        }
        glBindTexture(GL_TEXTURE_2D, 0);
        glBindFramebuffer(GL_FRAMEBUFFER, nearby);
        glViewport(0, 0, w, h);
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LEQUAL);
        glDepthMask(true);
        glClearBufferfv(GL_COLOR, 0, clear);
        glClear(GL_DEPTH_BUFFER_BIT);
    }

    void endNearby() {
        glBindFramebuffer(GL_FRAMEBUFFER, draw);
        glViewport(0, 0, width, height);
        glBindTexture(GL_TEXTURE_2D, nearbyTexture);
        glDisable(GL_DEPTH_TEST);
    }

    void shadowed(int background, float left, float top, float w, float h) {
        glActiveTexture(GL_TEXTURE3);
        glBindTexture(GL_TEXTURE_2D, reflection());
        glActiveTexture(GL_TEXTURE0);
        screen(background, left, 1 - top, w, -h, -2);
    }

    private void resolveColor() {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, draw);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, resolve);
        glBlitFramebuffer(0, 0, width, height, 0, 0, width, height, GL_COLOR_BUFFER_BIT, GL_NEAREST);
    }

    int reflection() {
        resolveColor();
        glBindFramebuffer(GL_FRAMEBUFFER, draw);
        return texture;
    }

    void finish(float alpha) {
        resolveColor();
        restore();
        glDisable(GL_DEPTH_TEST);
        glEnable(GL_BLEND);
        glActiveTexture(GL_TEXTURE0);
        screen(texture, 0, 0, 1, 1, alpha);
    }

    void restore() {
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, lastWriter);
        glBindFramebuffer(GL_READ_FRAMEBUFFER, lastReader);
        glViewport(viewport[0], viewport[1], viewport[2], viewport[3]);
    }

    private void screen(int source, float x, float y, float w, float h, float alpha) {
        glUseProgram(program);
        glBindTexture(GL_TEXTURE_2D, source);
        glUniform4f(bounds, x, y, w, h);
        glUniform1f(opacity, alpha);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }

    private void resize(int w, int h) {
        releaseTargets();
        int buffer = glGetInteger(GL_RENDERBUFFER_BINDING);
        try {
            width = w;
            height = h;
            // Keep the memory footprint bounded on high-DPI and ultrawide displays.
            int limit = (long) width * height <= 2_500_000 ? 4 : width * height <= 5_000_000 ? 2 : 1;
            samples = Math.min(limit, Math.max(1, glGetInteger(GL_MAX_SAMPLES)));
            resolve = glGenFramebuffers();
            glBindFramebuffer(GL_FRAMEBUFFER, resolve);
            texture = colorTexture(width, height);
            check();
            draw = glGenFramebuffers();
            glBindFramebuffer(GL_FRAMEBUFFER, draw);
            color = attachment(GL_RGBA8, GL_COLOR_ATTACHMENT0);
            depth = attachment(GL_DEPTH_COMPONENT24, GL_DEPTH_ATTACHMENT);
            check();
        } finally {
            glBindRenderbuffer(GL_RENDERBUFFER, buffer);
        }
    }

    private static int colorTexture(int w, int h) {
        int handle = glGenTextures();
        glBindTexture(GL_TEXTURE_2D, handle);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, (ByteBuffer) null);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, handle, 0);
        return handle;
    }

    private int attachment(int format, int target) {
        int handle = glGenRenderbuffers();
        glBindRenderbuffer(GL_RENDERBUFFER, handle);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, width, height);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, target, GL_RENDERBUFFER, handle);
        return handle;
    }

    private static void check() {
        int status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        if (status != GL_FRAMEBUFFER_COMPLETE) {
            throw new IllegalStateException("Incomplete menu framebuffer " + status);
        }
    }

    private void releaseTargets() {
        if (draw != 0) glDeleteFramebuffers(draw);
        if (resolve != 0) glDeleteFramebuffers(resolve);
        if (color != 0) glDeleteRenderbuffers(color);
        if (depth != 0) glDeleteRenderbuffers(depth);
        if (texture != 0) glDeleteTextures(texture);
        if (nearby != 0) glDeleteFramebuffers(nearby);
        if (nearbyDepth != 0) glDeleteRenderbuffers(nearbyDepth);
        if (nearbyTexture != 0) glDeleteTextures(nearbyTexture);
        nearby = nearbyDepth = nearbyTexture = 0;
        draw = resolve = color = depth = texture = width = height = 0;
    }

    @Override
    public void close() {
        releaseTargets();
        if (program != 0) glDeleteProgram(program);
        program = 0;
    }
}
