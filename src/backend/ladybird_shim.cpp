#include "ladybird_shim.h"

#include <AK/ByteBuffer.h>
#include <AK/ByteString.h>
#include <AK/NonnullOwnPtr.h>
#include <AK/Optional.h>
#include <AK/String.h>
#include <AK/StringView.h>
#include <AK/Utf16String.h>
#include <LibAudio/Audibility.h>
#include <LibCore/AnonymousBuffer.h>
#include <LibCore/EventLoop.h>
#include <LibGfx/Bitmap.h>
#include <LibGfx/Cursor.h>
#include <LibGfx/SystemTheme.h>
#include <LibMain/Main.h>
#include <LibURL/URL.h>
#include <LibWebCommon/Clipboard/SystemClipboard.h>
#include <LibWebCommon/Page/InputEvent.h>
#include <LibWebCommon/UIEvents/KeyCode.h>
#include <LibWebCommon/UIEvents/MouseButton.h>
#include <LibWebView/Application.h>
#include <LibWebView/Options.h>
#include <LibWebView/HeadlessWebView.h>
#include <LibWebView/Menu.h>

#include <cstdio>
#include <algorithm>
#include <cstring>
#include <string>
#include <vector>

static_assert(sizeof(URL::FFI::UrlComponents) == 36, "UrlComponents ABI mismatch with liblagom-url");
static_assert(sizeof(RequestServer::SiteBinding) == 1, "SiteBinding ABI mismatch with liblagom-requests");

namespace {

uint8_t map_cursor(Gfx::Cursor const& cursor)
{
    auto const* standard = cursor.get_pointer<Gfx::StandardCursor>();
    if (!standard)
        return 0;
    switch (*standard) {
    case Gfx::StandardCursor::Arrow:
        return 0;
    case Gfx::StandardCursor::IBeam:
        return 1;
    case Gfx::StandardCursor::Hand:
        return 2;
    case Gfx::StandardCursor::Crosshair:
        return 3;
    case Gfx::StandardCursor::Wait:
        return 4;
    case Gfx::StandardCursor::OpenHand:
        return 5;
    case Gfx::StandardCursor::ResizeHorizontal:
    case Gfx::StandardCursor::ResizeColumn:
        return 6;
    case Gfx::StandardCursor::ResizeVertical:
    case Gfx::StandardCursor::ResizeRow:
        return 7;
    default:
        return 0;
    }
}

void bitmap_to_rgba(Gfx::Bitmap const& bitmap, int width, int height, std::vector<uint8_t>& out)
{
    size_t const stride = static_cast<size_t>(width) * 4;
    out.resize(stride * static_cast<size_t>(height));

    auto const fmt = bitmap.format();
    for (int y = 0; y < height; ++y) {
        auto const* src = reinterpret_cast<uint8_t const*>(bitmap.scanline(y));
        auto* dst = out.data() + static_cast<size_t>(y) * stride;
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
}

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

    void create_platform_options(WebView::BrowserOptions& browser_options, WebView::RequestServerOptions&, WebView::WebContentOptions&) override
    {
        // Sandboxed helper processes (Compositor, WebContent, ...) get a
        // scrubbed environment, so the Vulkan loader cannot find the ICD's
        // transitive deps (e.g. libX11-xcb) and vkCreateInstance fails with
        // VK_ERROR_INCOMPATIBLE_DRIVER. rweb runs on the user's own desktop
        // under rcomp; keep helper processes unsandboxed so they inherit
        // LD_LIBRARY_PATH / VK_ICD_FILENAMES like the UI process does.
        browser_options.disable_sandbox = WebView::DisableSandbox::Yes;
    }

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
        bool is_private,
        RwebViewCallbacks callbacks
    )
    {
        auto privacy = is_private ? WebView::IsPrivate::Yes : WebView::IsPrivate::No;
        auto view = adopt_own(*new RwebWebView(move(theme), viewport_size, privacy, callbacks));
        view->m_device_pixel_ratio = dpr > 0.0 ? dpr : 1.0;
        view->initialize_tab(Web::HTML::VisibilityState::Visible);
        // GPU presentation (presents_from_cpu_memory(false)) yields
        // SharedImageBuffer DMA-BUFs, not CPU bitmaps. GPUI cannot import
        // DMA-BUF textures yet (retblast/gpui#8), so keep CPU presentation
        // until that lands; emit_current_frame() logs what the compositor
        // actually produced so a future flip is observable.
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

    void set_clipboard_text_and_paste(char const* text_utf8)
    {
        m_clipboard_text = text_utf8 ? text_utf8 : "";
        paste_from_clipboard();
    }

    void emit_nav_state()
    {
        if (!m_callbacks.on_nav_state)
            return;
        bool const can_back = navigate_back_action().enabled();
        bool const can_fwd = navigate_forward_action().enabled();
        m_callbacks.on_nav_state(m_callbacks.user_data, can_back, can_fwd);
    }

    void request_copy()
    {
        auto promise = selected_text();
        promise->when_resolved([this](ByteString const& text) {
            if (m_callbacks.on_clipboard_write)
                m_callbacks.on_clipboard_write(m_callbacks.user_data, text.characters());
        });
    }

    void request_cut()
    {
        auto promise = cut_selected_text();
        promise->when_resolved([this](ByteString const& text) {
            if (m_callbacks.on_clipboard_write)
                m_callbacks.on_clipboard_write(m_callbacks.user_data, text.characters());
        });
    }

protected:
    Web::Clipboard::SystemClipboardItem clipboard_item() const override
    {
        Web::Clipboard::SystemClipboardItem item;
        if (!m_clipboard_text.empty()) {
            item.system_clipboard_representations.append({
                "text/plain"_string,
                ByteString(m_clipboard_text.c_str()),
            });
        }
        return item;
    }

    void insert_clipboard_item(Web::Clipboard::SystemClipboardItem item) override
    {
        if (!m_callbacks.on_clipboard_write)
            return;
        for (auto const& repr : item.system_clipboard_representations) {
            if (repr.name == "text/plain"_string) {
                if (auto const* text = repr.data.get_pointer<ByteString>()) {
                    m_callbacks.on_clipboard_write(m_callbacks.user_data, text->characters());
                    return;
                }
            }
        }
    }

private:
    RwebWebView(
        Core::AnonymousBuffer theme,
        Web::DevicePixelSize viewport_size,
        WebView::IsPrivate privacy,
        RwebViewCallbacks callbacks
    )
        : WebView::HeadlessWebView(move(theme), viewport_size, privacy)
        , m_callbacks(callbacks)
    {
    }

    void wire_callbacks()
    {
        on_ready_to_paint = [this]() {
            if (crash_overlay_active()) {
                if (m_callbacks.on_crash) {
                    auto failed = crash_overlay_failed_url().to_byte_string();
                    m_callbacks.on_crash(m_callbacks.user_data, failed.characters());
                }
                return;
            }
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
            if (m_callbacks.on_url_change) {
                auto bs = url.to_byte_string();
                m_callbacks.on_url_change(m_callbacks.user_data, bs.characters());
            }
            emit_nav_state();
        };

        on_loading_state_change = [this](bool is_loading) {
            if (m_callbacks.on_loading_state_change)
                m_callbacks.on_loading_state_change(m_callbacks.user_data, is_loading);
            emit_nav_state();
        };

        on_load_finish = [this](URL::URL const& url) {
            emit_current_frame();
            if (m_callbacks.on_load_finish) {
                auto bs = url.to_byte_string();
                m_callbacks.on_load_finish(m_callbacks.user_data, bs.characters());
            }
            emit_nav_state();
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

        on_favicon_change = [this](Optional<Gfx::Bitmap const&> favicon) {
            if (!m_callbacks.on_favicon || !favicon.has_value())
                return;
            auto const& bmp = favicon.value();
            if (bmp.width() <= 0 || bmp.height() <= 0)
                return;
            bitmap_to_rgba(bmp, bmp.width(), bmp.height(), m_favicon_scratch);
            m_callbacks.on_favicon(
                m_callbacks.user_data,
                m_favicon_scratch.data(),
                static_cast<uint32_t>(bmp.width()),
                static_cast<uint32_t>(bmp.height())
            );
        };

        on_cursor_change = [this](Gfx::Cursor const& cursor) {
            if (m_callbacks.on_cursor_change)
                m_callbacks.on_cursor_change(m_callbacks.user_data, map_cursor(cursor));
        };

        on_audibility_changed = [this](Audio::Audibility audibility) {
            if (m_callbacks.on_audibility) {
                bool const audible = audibility == Audio::Audibility::Audible;
                m_callbacks.on_audibility(m_callbacks.user_data, audible);
            }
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
        if (!bitmap) {
            static bool logged_missing_bitmap = false;
            if (!logged_missing_bitmap) {
                logged_missing_bitmap = true;
                std::fprintf(stderr, "rweb: frame has no CPU bitmap (presents_from_cpu_memory=%d); "
                                     "GPU/DMA-BUF presentation cannot be displayed until GPUI imports DMA-BUF textures\n",
                             presents_from_cpu_memory() ? 1 : 0);
            }
            return;
        }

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
        bitmap_to_rgba(*bitmap, width, height, m_rgba_scratch);

        m_callbacks.on_frame(
            m_callbacks.user_data,
            m_rgba_scratch.data(),
            static_cast<uint32_t>(width),
            static_cast<uint32_t>(height),
            static_cast<uint32_t>(stride)
        );
    }

    RwebViewCallbacks m_callbacks;
    std::string m_clipboard_text;
    std::vector<uint8_t> m_rgba_scratch;
    std::vector<uint8_t> m_favicon_scratch;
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
    // GPU device identity is reported by Ladybird's compositor, not chosen
    // by the platform. Log it so Vulkan/compositor init failures are visible
    // instead of silently falling back to CPU presentation.
    engine->app->when_compositor_gpu_device_identity_is_known([](Optional<Gfx::GpuDeviceIdentity> const& identity) {
        if (identity.has_value()) {
            std::fprintf(stderr, "rweb: compositor GPU device identity reported (%zu bytes)\n", identity->bytes.size());
        } else {
            std::fprintf(stderr, "rweb: compositor reported no GPU device identity; CPU presentation in effect\n");
        }
    });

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

RwebView* rweb_view_create(
    RwebEngine* engine,
    uint32_t width,
    uint32_t height,
    double dpr,
    bool is_private,
    RwebViewCallbacks callbacks
)
{
    if (!engine || !engine->app)
        return nullptr;
    auto view = new RwebView();
    view->impl = RwebWebView::create_view(
        engine->theme,
        { static_cast<int>(width), static_cast<int>(height) },
        dpr,
        is_private,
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

void rweb_view_set_visible(RwebView* view, bool visible)
{
    if (!view || !view->impl)
        return;
    view->impl->set_system_visibility_state(
        visible ? Web::HTML::VisibilityState::Visible : Web::HTML::VisibilityState::Hidden
    );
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

void rweb_view_toggle_mute(RwebView* view)
{
    if (!view || !view->impl)
        return;
    view->impl->toggle_page_mute_state();
}

void rweb_view_select_all(RwebView* view)
{
    if (!view || !view->impl)
        return;
    view->impl->select_all();
}

void rweb_view_request_copy(RwebView* view)
{
    if (!view || !view->impl)
        return;
    view->impl->request_copy();
}

void rweb_view_request_cut(RwebView* view)
{
    if (!view || !view->impl)
        return;
    view->impl->request_cut();
}

void rweb_view_paste_text(RwebView* view, const char* text_utf8)
{
    if (!view || !view->impl)
        return;
    view->impl->set_clipboard_text_and_paste(text_utf8);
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
