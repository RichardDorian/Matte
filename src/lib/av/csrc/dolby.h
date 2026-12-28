/* Standard Dolby Vision on the Raspberry Pi 5 (decision 0070): the decoder's
 * frames, with their RPU, drawn by the GPU into the RGB frames the TV reads
 * the Dolby Vision signal from. The drawing is libpi_engine's
 * (package/pi-dv-engine), loaded when it is asked for: images without it
 * don't have this. */
#pragma once
#include <libavutil/frame.h>
#include <stddef.h>
#include <stdint.h>

struct dolby;
struct dolby_buffer; /* a frame drawn into */
struct dolby_layer;  /* subtitles, drawn into the signal */

/* Whether the engine is there and has a GPU for it: 1, else 0 and `why`. */
int dolby_available(char *why, int whylen);

/* Whether the frame's enhancement layer changes the picture (FEL): 1; 0 it
 * doesn't, or the frame has none; <0 not known. */
int dolby_needs_layer(const AVFrame *f);

/* For the frames, w x h, of a video of this Dolby Vision profile. */
struct dolby *dolby_open(int w, int h, int profile, char *why, int whylen);
void dolby_close(struct dolby *d); /* its buffers and layers released first */

/* A linear XRGB8888 DMA-BUF to draw into, as wide as the video and as high
 * or higher (`size` at least `stride` * (h + 1)); the fd stays the
 * caller's. */
struct dolby_buffer *dolby_buffer(struct dolby *d, int fd, int w, int h, int stride, size_t size);
void dolby_buffer_free(struct dolby *d, struct dolby_buffer *b);
/* A linear, premultiplied ARGB8888 sRGB DMA-BUF. */
struct dolby_layer *dolby_layer(struct dolby *d, int fd, int w, int h, int stride, size_t size);
void dolby_layer_free(struct dolby *d, struct dolby_layer *l);

/* Draw `f` into `b`, with `l` over it in its rows [y0, y1) (NULL: none),
 * and wait until it is there. 0, or <0 and `why`. */
int dolby_draw(struct dolby *d, const AVFrame *f, struct dolby_buffer *b, struct dolby_layer *l, int y0, int y1,
               char *why, int whylen);
