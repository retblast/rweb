#include "ladybird_shim.h"

#include <AK/ByteBuffer.h>
#include <AK/ByteString.h>
#include <AK/NonnullOwnPtr.h>
#include <AK/Optional.h>
#include <AK/String.h>
#include <AK/StringView.h>
#include <AK/Utf16String.h>
#include <LibCore/AnonymousBuffer.h>
#include <LibCore/EventLoop.h>
#include <LibGfx/Bitmap.h>
#include <LibGfx/SystemTheme.h>
#include <LibMain/Main.h>
#include <LibURL/URL.h>
#include <LibWebCommon/Page/InputEvent.h>
#include <LibWebCommon/UIEvents/KeyCode.h>
#include <LibWebCommon/UIEvents/MouseButton.h>
#include <LibWebView/Application.h>
#include <LibWebView/HeadlessWebView.h>

#include <algorithm>
#include <cstring>
#include <string>
#include <vector>

namespace {

class RwebApplication final : public WebView::Application {
public:
    static ErrorOr<NonnullOwnPtr<RwebApplication>> create(Main::Arguments const& arguments, ByteString ladybird_binary_path)
    {
        auto app = adopt_own(*new RwebApplication(move(ladybird_binary_path)));
        TRY(app->initialize(arguments));
        return app;
    }

protected:
    bool should_coordinate_browser_process() const override { return false; }
    bool should_use_os_geolocation() const override { return false; }

private:
    explicit RwebApplication(ByteString ladybird_binary_path)
        : WebView::Application(move(ladybird_binary_path))
    {
    }
};

class RwebWebView final : public WebView::HeadlessWebView {
public:
    static NonnullOwnPtr<RwebWebView> create_view(
        Core::AnonymousBuffer theme,
        Web::DevicePixelSize viewport_size,
        double dpr,
        RwebViewCallbacks callbacks
    )
    {
        auto view = adopt_own(*new RwebWebView(move(theme), viewport_size, callbacks));
        view->m_device_pixel_ratio = dpr > 0.0 ? dpr : 1.0;
        view->initialize_tab(Web::HTML::VisibilityState::Visible);
        view->set_presents_from_cpu_memory(true);
        view->set_has_system_focus(true);
        view->set_window_size({ static_cast<int>(viewport_size.width().value()), static_cast<int>(viewport_size.height().value()) });
        view->handle_resize();
        view->wire_callbacks();
        return view;
    }

    void resize_viewport(uint32_t width, uint32_t height, double dpr)
    {
        m_device_pixel_ratio = dpr > 0.0 ? dpr : 1.0;
        reset_viewport_size({ static_cast<int>(width), static_cast<int>(height) });
        set_window_size({ static_cast<int>(width), static_cast<int>(height) });
    }

private:
    RwebWebView(
        Core::AnonymousBuffer theme,
        Web::DevicePixelSize viewport_size,
        RwebViewCallbacks callbacks
    )
        : WebView::HeadlessWebView(move(theme), viewport_size, WebView::IsPrivate::No)
        , m_callbacks(callbacks)
    {
    }

    void wire_callbacks()
    {
        on_ready_to_paint = [this]() {
            emit_current_frame();
        };

        on_title_change = [this](Utf16String const& title) {
            if (!m_callbacks.on_title_change)
                return;
            auto utf8 = title.to_utf8();
            std::string s(utf8.bytes_as_string_view().characters_without_null_termination(), utf8.bytes().size());
            m_callbacks.on_title_change(m_callbacks.user_data, s.c_str());
        };

        on_url_change = [this](URL::URL const& url) {
            if (!m_callbacks.on_url_change)
                return;
            auto bs = url.to_byte_string();
            m_callbacks.on_url_change(m_callbacks.user_data, bs.characters());
        };

        on_loading_state_change = [this](bool is_loading) {
            if (m_callbacks.on_loading_state_change)
                m_callbacks.on_loading_state_change(m_callbacks.user_data, is_loading);
        };

        on_load_finish = [this](URL::URL const& url) {
            emit_current_frame();
            if (!m_callbacks.on_load_finish)
                return;
            auto bs = url.to_byte_string();
            m_callbacks.on_load_finish(m_callbacks.user_data, bs.characters());
        };

        on_link_hover = [this](URL::URL const& url) {
            if (!m_callbacks.on_link_hover)
                return;
            auto bs = url.to_byte_string();
            m_callbacks.on_link_hover(m_callbacks.user_data, bs.characters());
        };

        on_link_unhover = [this]() {
            if (m_callbacks.on_link_unhover)
                m_callbacks.on_link_unhover(m_callbacks.user_data);
        };

        on_find_in_page = [this](size_t current_match_index, Optional<size_t> const& total_match_count) {
            if (!m_callbacks.on_find_in_page)
                return;
            m_callbacks.on_find_in_page(
                m_callbacks.user_data,
                current_match_index,
                total_match_count.value_or(0),
                total_match_count.has_value()
            );
        };

        on_page_background_color_change = [this](Gfx::Color color) {
            if (!m_callbacks.on_background_color)
                return;
            m_callbacks.on_background_color(
                m_callbacks.user_data,
                color.red(),
                color.green(),
                color.blue(),
                color.alpha()
            );
        };
    }

    void emit_current_frame()
    {
        if (!m_callbacks.on_frame)
            return;

        Gfx::SharedImageBuffer* buf = nullptr;
        Web::DevicePixelSize painted_size {};

        if (m_front_bitmap.shared_image_buffer) {
            buf = m_front_bitmap.shared_image_buffer.ptr();
            painted_size = m_front_bitmap.last_painted_size;
        } else if (m_backup_shared_image_buffer) {
            buf = m_backup_shared_image_buffer.ptr();
            painted_size = m_backup_bitmap_size;
        }

        if (!buf)
            return;

        auto bitmap = buf->bitmap_if_present();
        if (!bitmap)
            return;

        auto const bmp_size = bitmap->size();
        int width = bmp_size.width();
        int height = bmp_size.height();
        if (painted_size.width() > 0 && painted_size.height() > 0) {
            width = std::min(width, painted_size.width().value());
            height = std::min(height, painted_size.height().value());
        }
        if (width <= 0 || height <= 0)
            return;

        size_t const stride = static_cast<size_t>(width) * 4;
        m_rgba_scratch.resize(stride * static_cast<size_t>(height));

        auto const fmt = bitmap->format();
        for (int y = 0; y < height; ++y) {
            auto const* src = reinterpret_cast<uint8_t const*>(bitmap->scanline(y));
            auto* dst = m_rgba_scratch.data() + static_cast<size_t>(y) * stride;
            if (fmt == Gfx::BitmapFormat::BGRA8888) {
                for (int x = 0; x < width; ++x) {
                    size_t const i = static_cast<size_t>(x) * 4;
                    dst[i + 0] = src[i + 2];
                    dst[i + 1] = src[i + 1];
                    dst[i + 2] = src[i + 0];
                    dst[i + 3] = src[i + 3];
                }
            } else {
                std::memcpy(dst, src, stride);
            }
        }

        m_callbacks.on_frame(
            m_callbacks.user_data,
            m_rgba_scratch.data(),
            static_cast<uint32_t>(width),
            static_cast<uint32_t>(height),
            static_cast<uint32_t>(stride)
        );
    }

    RwebViewCallbacks m_callbacks;
    std::vector<uint8_t> m_rgba_scratch;
};

static char* dup_error(char const* msg)
{
    size_t len = std::strlen(msg);
    char* out = new char[len + 1];
    std::memcpy(out, msg, len + 1);
    return out;
}

} // namespace

struct RwebEngine {
    OwnPtr<RwebApplication> app;
    Core::AnonymousBuffer theme;
    std::string argv0;
    std::vector<StringView> arg_views;
};

struct RwebView {
    OwnPtr<RwebWebView> impl;
};

extern "C" {

RwebEngine* rweb_engine_create(const char* ladybird_prefix, const char** error_out)
{
    if (!ladybird_prefix || ladybird_prefix[0] == '\0') {
        if (error_out)
            *error_out = dup_error("ladybird_prefix is empty");
        return nullptr;
    }

    auto engine = new RwebEngine();
    std::string prefix(ladybird_prefix);
    engine->argv0 = prefix + "/bin/Ladybird";
    engine->arg_views.push_back(StringView { engine->argv0.data(), engine->argv0.size() });

    Main::Arguments args;
    args.argc = 1;
    char* argv_arr[] = { engine->argv0.data(), nullptr };
    args.argv = argv_arr;
    args.strings = Span<StringView> { engine->arg_views.data(), engine->arg_views.size() };

    std::string app_path = prefix + "/Ladybird";
    auto app_or_err = RwebApplication::create(args, ByteString(app_path.c_str()));
    if (app_or_err.is_error()) {
        if (error_out) {
            auto formatted = ByteString::formatted("failed to initialize Ladybird application: {}", app_or_err.error());
            *error_out = dup_error(formatted.characters());
        }
        delete engine;
        return nullptr;
    }
    engine->app = app_or_err.release_value();

    std::string theme_path = prefix + "/share/Lagom/themes/Dark.ini";
    auto theme_or_err = Gfx::load_system_theme(ByteString(theme_path.c_str()));
    if (theme_or_err.is_error()) {
        theme_path = prefix + "/share/Lagom/themes/Default.ini";
        theme_or_err = Gfx::load_system_theme(ByteString(theme_path.c_str()));
    }
    if (!theme_or_err.is_error())
        engine->theme = theme_or_err.release_value();

    return engine;
}

void rweb_engine_destroy(RwebEngine* engine)
{
    delete engine;
}

void rweb_engine_pump_events(RwebEngine* engine, uint32_t wait_for_events)
{
    if (!engine)
        return;
    Core::EventLoop::current().pump(
        wait_for_events ? Core::EventLoop::WaitMode::WaitForEvents : Core::EventLoop::WaitMode::PollForEvents
    );
}

void rweb_engine_quit(RwebEngine* engine)
{
    if (!engine)
        return;
    Core::EventLoop::current().quit(0);
}

RwebView* rweb_view_create(RwebEngine* engine, uint32_t width, uint32_t height, double dpr, RwebViewCallbacks callbacks)
{
    if (!engine || !engine->app)
        return nullptr;
    auto view = new RwebView();
    view->impl = RwebWebView::create_view(
        engine->theme,
        { static_cast<int>(width), static_cast<int>(height) },
        dpr,
        callbacks
    );
    return view;
}

void rweb_view_destroy(RwebView* view)
{
    delete view;
}

void rweb_view_load_url(RwebView* view, const char* url_utf8)
{
    if (!view || !view->impl || !url_utf8)
        return;
    view->impl->load_from_user_input(StringView { url_utf8, std::strlen(url_utf8) });
}

void rweb_view_load_html(RwebView* view, const char* html_utf8)
{
    if (!view || !view->impl || !html_utf8)
        return;
    view->impl->load_html(StringView { html_utf8, std::strlen(html_utf8) });
}

void rweb_view_reload(RwebView* view, bool bypass_cache)
{
    if (!view || !view->impl)
        return;
    view->impl->reload(bypass_cache ? WebView::BypassCache::Yes : WebView::BypassCache::No);
}

void rweb_view_stop(RwebView* view)
{
    if (!view || !view->impl)
        return;
    view->impl->stop_loading();
}

void rweb_view_go_back(RwebView* view)
{
    if (!view || !view->impl)
        return;
    view->impl->traverse_the_history_by_delta(-1);
}

void rweb_view_go_forward(RwebView* view)
{
    if (!view || !view->impl)
        return;
    view->impl->traverse_the_history_by_delta(1);
}

void rweb_view_resize(RwebView* view, uint32_t width, uint32_t height, double dpr)
{
    if (!view || !view->impl || width == 0 || height == 0)
        return;
    view->impl->resize_viewport(width, height, dpr);
}

void rweb_view_set_zoom(RwebView* view, double zoom_level)
{
    if (!view || !view->impl)
        return;
    view->impl->set_zoom(zoom_level);
}

void rweb_view_reset_zoom(RwebView* view)
{
    if (!view || !view->impl)
        return;
    view->impl->reset_zoom();
}

void rweb_view_mouse_event(
    RwebView* view,
    uint8_t event_type,
    int32_t x,
    int32_t y,
    uint32_t button,
    uint32_t buttons,
    uint32_t modifiers,
    int32_t click_count
)
{
    if (!view || !view->impl)
        return;
    Web::MouseEvent event;
    event.type = static_cast<Web::MouseEvent::Type>(event_type);
    event.position = { x, y };
    event.screen_position = { x, y };
    event.button = static_cast<Web::UIEvents::MouseButton>(button);
    event.buttons = static_cast<Web::UIEvents::MouseButton>(buttons);
    event.modifiers = static_cast<Web::UIEvents::KeyModifier>(modifiers);
    event.click_count = click_count;
    view->impl->enqueue_input_event(move(event));
}

void rweb_view_wheel_event(
    RwebView* view,
    int32_t x,
    int32_t y,
    double delta_x,
    double delta_y,
    bool precise,
    uint32_t modifiers
)
{
    if (!view || !view->impl)
        return;
    Web::MouseEvent event;
    event.type = Web::MouseEvent::Type::MouseWheel;
    event.position = { x, y };
    event.screen_position = { x, y };
    event.modifiers = static_cast<Web::UIEvents::KeyModifier>(modifiers);
    event.wheel_delta_x = delta_x;
    event.wheel_delta_y = delta_y;
    event.wheel_delta_precision = precise ? Web::WheelDeltaPrecision::Precise : Web::WheelDeltaPrecision::Discrete;
    event.wheel_tick_120ths_x = Web::wheel_tick_120ths_from_pixel_delta(delta_x, event.wheel_delta_precision);
    event.wheel_tick_120ths_y = Web::wheel_tick_120ths_from_pixel_delta(delta_y, event.wheel_delta_precision);
    view->impl->enqueue_input_event(move(event));
}

void rweb_view_key_event(
    RwebView* view,
    bool is_key_down,
    uint32_t key_code,
    uint32_t modifiers,
    uint32_t code_point,
    bool repeat
)
{
    if (!view || !view->impl)
        return;
    Web::KeyEvent event;
    event.type = is_key_down ? Web::KeyEvent::Type::KeyDown : Web::KeyEvent::Type::KeyUp;
    event.key = static_cast<Web::UIEvents::KeyCode>(key_code);
    event.modifiers = static_cast<Web::UIEvents::KeyModifier>(modifiers);
    event.code_point = code_point;
    event.repeat = repeat;
    event.should_insert_text = is_key_down && code_point >= 0x20 && code_point != 0x7f;
    view->impl->enqueue_input_event(move(event));
}

void rweb_view_find_in_page(RwebView* view, const char* query_utf8)
{
    if (!view || !view->impl || !query_utf8)
        return;
    auto query = Utf16String::from_utf8(StringView { query_utf8, std::strlen(query_utf8) });
    view->impl->find_in_page(query);
}

void rweb_view_find_next(RwebView* view)
{
    if (!view || !view->impl)
        return;
    view->impl->find_in_page_next_match();
}

void rweb_view_find_prev(RwebView* view)
{
    if (!view || !view->impl)
        return;
    view->impl->find_in_page_previous_match();
}

void rweb_view_find_end(RwebView* view)
{
    if (!view || !view->impl)
        return;
    view->impl->find_in_page_end();
}

} // extern "C"
