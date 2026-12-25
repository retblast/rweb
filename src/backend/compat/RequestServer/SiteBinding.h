#pragma once

#include <AK/Optional.h>
#include <AK/Utf16String.h>

namespace RequestServer {

struct SiteBinding {
    Optional<Utf16String> top_level_site;
};

}
