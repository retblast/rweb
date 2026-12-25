#pragma once

#include <AK/Types.h>

namespace RequestServer {

enum class RequestType : u8 {
    Main,
    Subresource,
};

}
