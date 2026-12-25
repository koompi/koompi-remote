// C interface of crates/kr-mobile (src/ffi.rs). Keep both in step.
#ifndef KR_MOBILE_H
#define KR_MOBILE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
  float scale;
  float x;
  float y;
  float pointer_x;
  float pointer_y;
  bool pointer_visible;
  uint32_t holds;
  uint32_t taps;
  uint32_t clicks;
} KrLayout;

typedef struct {
  uint32_t epoch;
  uint32_t width;
  uint32_t height;
  uint64_t generation;
  KrLayout layout;
} KrFrame;

bool kr_start(const char *config);
char *kr_call(const char *name, const char *args);
char *kr_next_state(uint64_t seen, uint32_t timeout_ms);
char *kr_take_clipboard(void);
void kr_free(char *s);

bool kr_frame(float width, float height, double now, KrFrame *out);
uint64_t kr_screen_tile(uint32_t epoch, uint32_t index, uint64_t seen, uint8_t *out, size_t len);

void kr_touch(int32_t phase, int64_t id, float x, float y, double now);
void kr_pad(int32_t phase, int64_t id, float x, float y, double now);
void kr_show_all(void);
void kr_type(const char *text, const char *modifiers);
void kr_key(const char *code, bool down);
void kr_release_all(void);

#endif
