#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct RwebEngine RwebEngine;
typedef struct RwebView RwebView;

typedef struct RwebViewCallbacks {
    void* user_data;
    void (*on_frame)(void* user_data, const uint8_t* rgba, uint32_t width, uint32_t height, uint32_t stride);
    void (*on_title_change)(void* user_data, const char* title_utf8);
    void (*on_url_change)(void* user_data, const char* url_utf8);
    void (*on_loading_state_change)(void* user_data, bool is_loading);
    void (*on_load_finish)(void* user_data, const char* url_utf8);
    void (*on_link_hover)(void* user_data, const char* url_utf8);
    void (*on_link_unhover)(void* user_data);
    void (*on_find_in_page)(void* user_data, size_t current_match, size_t total_matches, bool has_total);
    void (*on_background_color)(void* user_data, uint8_t r, uint8_t g, uint8_t b, uint8_t a);
    void (*on_nav_state)(void* user_data, bool can_go_back, bool can_go_forward);
    void (*on_favicon)(void* user_data, const uint8_t* rgba, uint32_t width, uint32_t height);
    void (*on_cursor_change)(void* user_data, uint8_t cursor_kind);
    void (*on_audibility)(void* user_data, bool is_audible);
    void (*on_crash)(void* user_data, const char* failed_url_utf8);
    void (*on_clipboard_write)(void* user_data, const char* text_utf8);
} RwebViewCallbacks;

RwebEngine* rweb_engine_create(const char* ladybird_prefix, const char** error_out);
void rweb_engine_destroy(RwebEngine* engine);
void rweb_engine_pump_events(RwebEngine* engine, uint32_t wait_for_events);
void rweb_engine_quit(RwebEngine* engine);

RwebView* rweb_view_create(
    RwebEngine* engine,
    uint32_t width,
    uint32_t height,
    double dpr,
    bool is_private,
    RwebViewCallbacks callbacks
);
void rweb_view_destroy(RwebView* view);

void rweb_view_load_url(RwebView* view, const char* url_utf8);
void rweb_view_load_html(RwebView* view, const char* html_utf8);
void rweb_view_reload(RwebView* view, bool bypass_cache);
void rweb_view_stop(RwebView* view);
void rweb_view_go_back(RwebView* view);
void rweb_view_go_forward(RwebView* view);

void rweb_view_resize(RwebView* view, uint32_t width, uint32_t height, double dpr);
void rweb_view_set_visible(RwebView* view, bool visible);
void rweb_view_set_zoom(RwebView* view, double zoom_level);
void rweb_view_reset_zoom(RwebView* view);
void rweb_view_toggle_mute(RwebView* view);

void rweb_view_select_all(RwebView* view);
void rweb_view_request_copy(RwebView* view);
void rweb_view_request_cut(RwebView* view);
void rweb_view_paste_text(RwebView* view, const char* text_utf8);

void rweb_view_mouse_event(
    RwebView* view,
    uint8_t event_type,
    int32_t x,
    int32_t y,
    uint32_t button,
    uint32_t buttons,
    uint32_t modifiers,
    int32_t click_count
);

void rweb_view_wheel_event(
    RwebView* view,
    int32_t x,
    int32_t y,
    double delta_x,
    double delta_y,
    bool precise,
    uint32_t modifiers
);

void rweb_view_key_event(
    RwebView* view,
    bool is_key_down,
    uint32_t key_code,
    uint32_t modifiers,
    uint32_t code_point,
    bool repeat
);

void rweb_view_find_in_page(RwebView* view, const char* query_utf8);
void rweb_view_find_next(RwebView* view);
void rweb_view_find_prev(RwebView* view);
void rweb_view_find_end(RwebView* view);

#ifdef __cplusplus
}
#endif
