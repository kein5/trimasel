// Standalone checks for the texture-full readback diagnostic. No OpenVR runtime needed.
#include "frame.h"

#include <array>
#include <cstdlib>
#include <set>

void check(bool ok) {
    if (!ok) std::abort();
}

int main() {
    std::set<uint32_t> colors;
    for (unsigned n = 1; n <= 1100; ++n) {
        const auto pixel = frame::color(n);
        check((pixel >> 24) == 255);
        check(colors.insert(pixel).second);
    }

    const auto first = frame::count(std::array{frame::color(0), frame::color(1)}, 1);
    check(first.current == 1 && first.previous == 0 && first.other == 1);

    const auto old = frame::color(255);
    const auto current = frame::color(256);
    const auto stale = frame::count(std::array{old, old}, 256);
    check(stale.current == 0 && stale.previous == 2 && stale.other == 0);

    const auto mixed = frame::count(std::array{current, old, frame::color(254), current, 0u}, 256);
    check(mixed.current == 2 && mixed.previous == 1 && mixed.other == 2);
}
