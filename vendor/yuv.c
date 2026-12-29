// yuv: a check for the test. Videos reach the screen as buffers with a plane of brightness and two of colour. Fills one from the CPU,
// draws it with OpenGL as SurfaceFlinger does, twice with other colours, and says whether they came out right.
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES2/gl2.h>
#include <GLES2/gl2ext.h>
#include <android/hardware_buffer.h>
#include <stdio.h>

static int W = 390, H = 262; // no multiple of any alignment

#define say(...) (printf("yuv: " __VA_ARGS__), puts(""))

static GLuint shader(GLenum kind, const char *source) {
    GLuint s = glCreateShader(kind);
    glShaderSource(s, 1, &source, NULL);
    glCompileShader(s);
    return s;
}

// Y, U and V of the four quarters, left to right and top to bottom; `turn` moves them on.
static const unsigned char colours[4][3] = {{60, 90, 200}, {200, 160, 80}, {120, 60, 60}, {90, 200, 140}};

static void check(EGLDisplay d, int format, const char *name) {
    AHardwareBuffer_Desc desc = {.width = W, .height = H, .layers = 1, .format = format,
        .usage = AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN | AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE};
    AHardwareBuffer *b;
    if (AHardwareBuffer_allocate(&desc, &b)) { say("%s: no buffer", name); return; }
    EGLImageKHR (*create)(EGLDisplay, EGLContext, EGLenum, EGLClientBuffer, const EGLint *) = (void *)eglGetProcAddress("eglCreateImageKHR");
    EGLClientBuffer (*client)(const AHardwareBuffer *) = (void *)eglGetProcAddress("eglGetNativeClientBufferANDROID");
    void (*target)(GLenum, GLeglImageOES) = (void *)eglGetProcAddress("glEGLImageTargetTexture2DOES");
    EGLImageKHR image = EGL_NO_IMAGE_KHR;
    int wrong = 0, seen[4][3];
    for (int turn = 0; turn < 2; turn++) {
        AHardwareBuffer_Planes p;
        if (AHardwareBuffer_lockPlanes(b, AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN, -1, NULL, &p) || p.planeCount != 3) { say("%s: WRONG: cannot be written", name); return; }
        // The decoders take this for granted (system/graphics.h).
        if (format == 0x32315659 && p.planes[1].rowStride != (p.planes[0].rowStride / 2 + 15) / 16 * 16) say("%s: WRONG: rows of colour of %u", name, p.planes[1].rowStride);
        for (int i = 0; i < 3; i++) {
            int w = i ? W / 2 : W, h = i ? H / 2 : H;
            for (int y = 0; y < h; y++) for (int x = 0; x < w; x++)
                ((unsigned char *)p.planes[i].data)[y * p.planes[i].rowStride + x * p.planes[i].pixelStride] = colours[((y >= h / 2) * 2 + (x >= w / 2) + turn) % 4][i];
        }
        AHardwareBuffer_unlock(b, NULL);
        if (!turn) say("%s: strides %u %u %u, pixels %u %u %u, V %+d, U %+d", name, p.planes[0].rowStride, p.planes[1].rowStride, p.planes[2].rowStride, p.planes[0].pixelStride, p.planes[1].pixelStride, p.planes[2].pixelStride,
            (int)((char *)p.planes[2].data - (char *)p.planes[0].data), (int)((char *)p.planes[1].data - (char *)p.planes[0].data));
        if (!image) image = create(d, EGL_NO_CONTEXT, EGL_NATIVE_BUFFER_ANDROID, client(b), NULL);
        if (!image) { say("%s: WRONG: no picture, 0x%x", name, eglGetError()); return; }
        target(GL_TEXTURE_EXTERNAL_OES, image);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        for (int q = 0; q < 4; q++) {
            unsigned char got[4];
            glReadPixels(97 + (q % 2) * 195, 65 + (q / 2) * 131, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, got);
            // Which of the four came out: as BT.601 has it, and any other kind of YUV is nearer to that than to the next colour.
            int best = 0, least = 1 << 30;
            for (int c = 0; c < 4; c++) {
                float y = 1.164f * (colours[c][0] - 16), u = colours[c][1] - 128, v = colours[c][2] - 128;
                int dr = y + 1.596f * v - got[0], dg = y - 0.392f * u - 0.813f * v - got[1], db = y + 2.017f * u - got[2], off = dr * dr + dg * dg + db * db;
                if (off < least) { least = off; best = c; }
            }
            for (int i = 0; i < 3; i++) seen[q][i] = got[i];
            wrong |= (best != (q + turn) % 4 || least > 6000) << (turn * 4 + q);
        }
    }
    if (wrong || glGetError()) say("%s: WRONG %x: %d,%d,%d %d,%d,%d %d,%d,%d %d,%d,%d", name, wrong, seen[0][0], seen[0][1], seen[0][2], seen[1][0], seen[1][1], seen[1][2],
        seen[2][0], seen[2][1], seen[2][2], seen[3][0], seen[3][1], seen[3][2]);
    else say("%s: right", name);
}

int main() {
    EGLDisplay d = eglGetDisplay(EGL_DEFAULT_DISPLAY);
    EGLConfig config;
    EGLint n = 0;
    eglInitialize(d, NULL, NULL);
    eglChooseConfig(d, (EGLint[]){EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_RED_SIZE, 8, EGL_NONE}, &config, 1, &n);
    EGLSurface s = eglCreatePbufferSurface(d, config, (EGLint[]){EGL_WIDTH, 390, EGL_HEIGHT, 262, EGL_NONE});
    EGLContext c = eglCreateContext(d, config, EGL_NO_CONTEXT, (EGLint[]){EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE});
    if (n != 1 || !eglMakeCurrent(d, s, s, c)) { say("no OpenGL: 0x%x", eglGetError()); return 1; }
    GLuint p = glCreateProgram();
    glAttachShader(p, shader(GL_VERTEX_SHADER, "attribute vec2 a; varying vec2 t; void main() { t = a; gl_Position = vec4(a * 2.0 - 1.0, 0.0, 1.0); }"));
    glAttachShader(p, shader(GL_FRAGMENT_SHADER, "#extension GL_OES_EGL_image_external : require\nprecision mediump float; varying vec2 t; uniform samplerExternalOES s; void main() { gl_FragColor = texture2D(s, t); }"));
    glBindAttribLocation(p, 0, "a");
    glLinkProgram(p);
    glUseProgram(p);
    static const float corners[] = {0, 0, 1, 0, 0, 1, 1, 1};
    glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 0, corners);
    glEnableVertexAttribArray(0);
    glViewport(0, 0, 390, 262);
    GLuint t;
    glGenTextures(1, &t);
    glBindTexture(GL_TEXTURE_EXTERNAL_OES, t);
    glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    check(d, AHARDWAREBUFFER_FORMAT_Y8Cb8Cr8_420, "420_888");
    check(d, 0x32315659, "YV12");
    // As large as a phone's wallpaper.
    W = 1080, H = 2400;
    check(d, AHARDWAREBUFFER_FORMAT_Y8Cb8Cr8_420, "420_888, large");
    check(d, 0x32315659, "YV12, large");
    say("drawn by %s", (const char *)glGetString(GL_RENDERER));
}
