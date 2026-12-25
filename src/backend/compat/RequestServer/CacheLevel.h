#pragma once

#include <AK/Types.h>

namespace RequestServer {

enum class CacheLevel : u8 {
    ResolveOnly,
    CreateConnection,
};

}
