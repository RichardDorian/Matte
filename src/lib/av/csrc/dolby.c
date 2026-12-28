/* See dolby.h. pi_engine.h is the engine's own header (GPL-2.0-or-later,
 * dangerouslaser/libreelec-rpi-dv, engine 0.5.0), unchanged. */
#include "dolby.h"
#include "pi_engine.h"

#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>

#define STR_(x) #x
#define STR(x) STR_(x)
#define ENGINE "libpi_engine.so." STR(PI_API_VERSION)

/* The engine's functions used here. */
#define FUNCTIONS(F)                                                                                                   \
    F(pi_api_version) F(pi_strerror) F(pi_options_default) F(pi_probe) F(pi_engine_create) F(pi_engine_configure)      \
    F(pi_engine_describe) F(pi_engine_destroy) F(pi_stream_open) F(pi_stream_close) F(pi_output_import)                \
    F(pi_output_release) F(pi_output_wait) F(pi_overlay_import) F(pi_overlay_release) F(pi_render)                     \
    F(pi_chroma_top_left) F(pi_frame_needs_el)

static struct {
#define MEMBER(name) __typeof__(name) *name;
    FUNCTIONS(MEMBER)
} pi;
static char load_error[160];

static void load(void) {
    /* Kept for good: the Vulkan driver behind it doesn't like to go. */
    void *lib = dlopen(ENGINE, RTLD_NOW | RTLD_LOCAL);
    if (!lib) {
        snprintf(load_error, sizeof load_error, "%s", dlerror());
        return;
    }
#define LOAD(name)                                                                                                     \
    if (!(pi.name = (__typeof__(name) *)dlsym(lib, #name)))                                                            \
        snprintf(load_error, sizeof load_error, ENGINE " has no " #name);
    FUNCTIONS(LOAD)
    if (!load_error[0] && pi.pi_api_version() != PI_API_VERSION)
        snprintf(load_error, sizeof load_error, ENGINE " is of version %d", pi.pi_api_version());
}

static int loaded(char *why, int whylen) {
    static pthread_once_t once = PTHREAD_ONCE_INIT;
    pthread_once(&once, load);
    if (load_error[0] && why)
        snprintf(why, whylen, "%s", load_error);
    return !load_error[0];
}

int dolby_available(char *why, int whylen) {
    if (!loaded(why, whylen))
        return 0;
    struct pi_probe_info info;
    int r = pi.pi_probe(NULL, &info);
    if (r < 0)
        snprintf(why, whylen, "%s", pi.pi_strerror(r));
    else if (info.cpu)
        snprintf(why, whylen, "no GPU, only %s", info.device);
    return r >= 0 && !info.cpu;
}

int dolby_needs_layer(const AVFrame *f) { return loaded(NULL, 0) ? pi.pi_frame_needs_el(f) : -1; }

struct dolby {
    struct pi_engine *e;
    struct pi_options o;
    struct pi_stream_info stream;
};

struct dolby *dolby_open(int w, int h, int profile, char *why, int whylen) {
    if (!loaded(why, whylen))
        return NULL;
    struct dolby *d = calloc(1, sizeof *d);
    if (!d)
        return NULL;
    d->stream = (struct pi_stream_info){.width = (uint32_t)w, .height = (uint32_t)h, .profile = profile};
    pi.pi_options_default(&d->o);
    int r = pi.pi_engine_create(&d->o, &d->e);
    if (r < 0)
        d->e = NULL;
    else
        r = pi.pi_stream_open(d->e, &d->stream);
    if (r < 0) {
        snprintf(why, whylen, "%s", pi.pi_strerror(r));
        dolby_close(d);
        return NULL;
    }
    return d;
}

void dolby_close(struct dolby *d) {
    if (d && d->e) {
        pi.pi_stream_close(d->e);
        pi.pi_engine_destroy(d->e);
    }
    free(d);
}

struct dolby_buffer *dolby_buffer(struct dolby *d, int fd, int w, int h, int stride, size_t size) {
    struct pi_output *o = NULL;
    int r = pi.pi_output_import(d->e, fd, (uint32_t)w, (uint32_t)h, (uint32_t)stride, size, &o);
    return r < 0 ? NULL : (struct dolby_buffer *)o;
}

void dolby_buffer_free(struct dolby *d, struct dolby_buffer *b) {
    pi.pi_output_release(d->e, (struct pi_output *)b);
}

struct dolby_layer *dolby_layer(struct dolby *d, int fd, int w, int h, int stride, size_t size) {
    struct pi_overlay *o = NULL;
    int r = pi.pi_overlay_import(d->e, fd, (uint32_t)w, (uint32_t)h, (uint32_t)stride, size, &o);
    return r < 0 ? NULL : (struct dolby_layer *)o;
}

void dolby_layer_free(struct dolby *d, struct dolby_layer *l) {
    pi.pi_overlay_release(d->e, (struct pi_overlay *)l);
}

int dolby_draw(struct dolby *d, const AVFrame *f, struct dolby_buffer *b, struct dolby_layer *l, int y0, int y1,
               char *why, int whylen) {
    struct pi_output *out = (struct pi_output *)b;
    struct pi_frame p = {
        .bl = f,
        .chroma_top_left = pi.pi_chroma_top_left(f, d->stream.profile),
        .pts_us = f->pts,
        .acquire_fd = -1,
        .overlay = (struct pi_overlay *)l,
        .overlay_rect = {{0, (uint32_t)y0, d->stream.width, (uint32_t)y1}},
        .overlay_fd = -1,
    };
    int r = pi.pi_render(d->e, &p, out, NULL);
    if (r == PI_E_UNSUPPORTED_PLAN && d->o.filters == PI_FILTERS_CB1) {
        /* The default filters refuse some single-layer video (Profile 8.1
         * whose chroma is mapped by MMR); the others take it. */
        d->o.filters = PI_FILTERS_PHASE;
        r = pi.pi_engine_configure(d->e, &d->o);
        if (r >= 0)
            r = pi.pi_stream_open(d->e, &d->stream);
        if (r >= 0)
            r = pi.pi_render(d->e, &p, out, NULL);
    }
    /* Waited for here, not by the display: the frame is given to the shell
     * complete. */
    if (r >= 0)
        r = pi.pi_output_wait(d->e, out);
    if (r < 0)
        snprintf(why, whylen, "%s", pi.pi_strerror(r));
    return r < 0 ? r : 0;
}
