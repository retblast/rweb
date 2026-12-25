#pragma once

#include <AK/Types.h>

namespace URL::FFI {

constexpr inline u32 URL_OFFSET_NONE = 0xFFFF'FFFFu;

enum class HostKind : u8 {
    Null,
    Domain,
    Ipv4,
    Ipv6,
    Opaque,
};

enum class SchemeType : u8 {
    NotSpecial,
    Http,
    Https,
    Ws,
    Wss,
    File,
    Ftp,
};

struct UrlComponents {
    u32 scheme_end;
    u32 username_end;
    u32 host_start;
    u32 host_end;
    u32 path_start;
    u32 query_start;
    u32 fragment_start;
    u16 port;
    bool has_port;
    HostKind host_kind;
    SchemeType scheme_type;
    bool has_opaque_path;
};

struct RustUrl;

}
