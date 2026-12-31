#pragma once

#include <cstdint>

namespace frame {
// Spread the frame number over the low four bits of each color channel.
// This changes every pixel without large brightness changes between frames.
constexpr uint32_t color(unsigned n) {
    return 0xff302010u | (n & 0x00fu) | ((n & 0x0f0u) << 4) | ((n & 0xf00u) << 8);
}

struct Counts {
    unsigned current = 0;
    unsigned previous = 0;
    unsigned other = 0;
};

template<typename Pixels>
Counts count(const Pixels& pixels, unsigned n) {
    Counts counts;
    for (const auto pixel : pixels) {
        if (pixel == color(n)) ++counts.current;
        else if (n > 1 && pixel == color(n - 1)) ++counts.previous;
        else ++counts.other;
    }
    return counts;
}
} // namespace frame
